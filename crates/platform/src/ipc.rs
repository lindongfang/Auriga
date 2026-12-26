//! 短路径本机 Owner 通道（Windows 命名管道 / Unix 短路径 UDS）与对端操作系统用户及受管进程树核验。

use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::error::PlatformError;
use crate::paths::canonicalize_workspace_path;
use crate::process::ManagedProcessRegistry;

#[cfg(unix)]
mod unix_connect;

/// Unix `sockaddr_un.sun_path` 安全字节长度上限（macOS 上限 104 字节含结尾 NUL，因此路径必须严格 `< 104`）。
pub const MAX_UNIX_SOCKET_PATH_BYTES: usize = 103;

/// 本机通道连接对端身份（供上层准入模块比对操作系统用户标识）。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LocalPeerIdentity {
    /// 对端操作系统用户标识（Windows 为 SID 字符串，Unix 为十进制 `uid` 字符串）。
    pub os_user_id: String,
    /// 对端操作系统进程标识（PID）。
    pub pid: u32,
}

/// 读取当前宿主进程对应的操作系统用户身份标识（Windows 返回 SID，Unix 返回十进制 `geteuid()`）。
///
/// # Errors
///
/// Windows 读取进程 Token 或转换 SID 失败时返回 [`PlatformError::Io`]。
pub fn current_os_user_id() -> Result<String, PlatformError> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        // SAFETY: `GetCurrentProcess()` 返回当前进程伪句柄，无需关闭。
        let current = unsafe { GetCurrentProcess() };
        read_windows_process_sid(current)
    }

    #[cfg(unix)]
    {
        // SAFETY: `geteuid()` 为无参数只读 POSIX 调用。
        let uid = unsafe { libc::geteuid() };
        Ok(uid.to_string())
    }
}

/// 跨平台本机 Owner 通道端点（Windows 为具名管道，Unix 为 `< 104` 字节的短路径 UDS）。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LocalOwnerEndpoint {
    #[cfg(windows)]
    pipe_name: String,
    #[cfg(unix)]
    socket_path: PathBuf,
    #[cfg(unix)]
    parent_dir: PathBuf,
}

impl LocalOwnerEndpoint {
    /// 基于宿主数据目录生成确定性、符合平台长度硬约束的本机 Owner 通道端点。
    ///
    /// - **Windows**：生成 `\\.\pipe\auriga-<16位十六进制哈希>`；
    /// - **Unix**：优先尝试 `$XDG_RUNTIME_DIR/auriga/<hash>.sock`，若 `$XDG_RUNTIME_DIR` 缺失或
    ///   拼接后总字节数达到 `104` 及以上，自动回退至 `/tmp/au-<uid>/<hash>.sock`，并严格断言 `< 104` 字节。
    ///
    /// # Errors
    ///
    /// 数据目录为空或无法生成低于 `104` 字节的合法 Unix 路径时返回错误。
    pub fn for_data_dir(data_dir: &Path) -> Result<Self, PlatformError> {
        if data_dir.as_os_str().is_empty() {
            return Err(PlatformError::InvalidPath {
                context: "派生本机通道端点时数据目录不能为空",
            });
        }
        let hash = data_dir_short_hash(data_dir)?;
        Self::from_tag(&format!("{hash:016x}"))
    }

    /// 计算用于派生短路径通道标签的确定性 64 位 FNV-1a 哈希（供主通道与上行旁路共用）。
    ///
    /// # Errors
    ///
    /// 当 `data_dir` 为空路径时返回 [`PlatformError::InvalidPath`]。
    pub fn data_dir_hash(data_dir: &Path) -> Result<u64, PlatformError> {
        data_dir_short_hash(data_dir)
    }

    /// 按显式短标签构造端点（主要用于跨测试隔离）。
    ///
    /// # Errors
    ///
    /// 标签为空或路径超限时返回错误。
    pub fn from_tag(tag: &str) -> Result<Self, PlatformError> {
        let clean: String = tag
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .take(24)
            .collect();
        if clean.is_empty() {
            return Err(PlatformError::InvalidPath {
                context: "本机通道标签不能为空",
            });
        }

        #[cfg(windows)]
        {
            Ok(Self {
                pipe_name: format!(r"\\.\pipe\auriga-{clean}"),
            })
        }

        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            // SAFETY: `geteuid()` 为只读 POSIX 调用。
            let uid = unsafe { libc::geteuid() };
            let candidate_xdg = std::env::var_os("XDG_RUNTIME_DIR")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|base| {
                    let parent = base.join("auriga");
                    let sock = parent.join(format!("{clean}.sock"));
                    (parent, sock)
                })
                .filter(|(_, sock)| {
                    sock.as_os_str().as_bytes().len() <= MAX_UNIX_SOCKET_PATH_BYTES
                });

            let (parent_dir, socket_path) = if let Some(pair) = candidate_xdg {
                pair
            } else {
                let parent = PathBuf::from(format!("/tmp/au-{uid}"));
                let sock = parent.join(format!("{clean}.sock"));
                (parent, sock)
            };

            let byte_len = socket_path.as_os_str().as_bytes().len();
            if byte_len > MAX_UNIX_SOCKET_PATH_BYTES {
                return Err(PlatformError::PathTooLong {
                    actual_bytes: byte_len,
                    max_bytes: MAX_UNIX_SOCKET_PATH_BYTES,
                });
            }

            Ok(Self {
                socket_path,
                parent_dir,
            })
        }
    }

    /// 返回文本形式端点表示（Windows 命名管道名或 Unix 套接字路径）。
    #[must_use]
    pub fn as_display_path(&self) -> String {
        #[cfg(windows)]
        {
            self.pipe_name.clone()
        }
        #[cfg(unix)]
        {
            self.socket_path.to_string_lossy().into_owned()
        }
    }

    /// 若运行在 Unix 上，返回实际套接字文件路径。
    #[cfg(unix)]
    #[must_use]
    pub fn unix_socket_path(&self) -> &Path {
        &self.socket_path
    }

    /// 若运行在 Unix 上，返回专属 `0700` 短路径父目录。
    #[cfg(unix)]
    #[must_use]
    pub fn unix_parent_dir(&self) -> &Path {
        &self.parent_dir
    }
}

/// 跨平台核验逻辑：对端用户必须等于当前用户，且不得属于任何受管子进程树。
pub(crate) fn verify_peer_identity(
    peer: &LocalPeerIdentity,
    expected_user: &str,
    registry: &ManagedProcessRegistry,
) -> Result<(), PlatformError> {
    if !peer.os_user_id.eq_ignore_ascii_case(expected_user) {
        return Err(PlatformError::PeerRejected {
            reason: "对端操作系统用户与节点所有者不匹配",
        });
    }
    if peer.pid == 0 {
        return Err(PlatformError::PeerRejected {
            reason: "无法识别对端有效进程标识",
        });
    }
    if registry.peer_membership(peer.pid) != Some(false) {
        return Err(PlatformError::PeerRejected {
            reason: "无法排除受管进程树，拒绝连接本机 Owner 通道",
        });
    }
    Ok(())
}

/// 本机 Owner 通道服务端监听器（内置对端用户与受管进程树核验）。
#[derive(Debug)]
pub struct LocalOwnerListener {
    endpoint: LocalOwnerEndpoint,
    owner_user_id: String,
    registry: Arc<ManagedProcessRegistry>,
    #[cfg(windows)]
    next_pipe: Option<OwnedPipeHandle>,
    #[cfg(unix)]
    listener: std::os::unix::net::UnixListener,
}

impl LocalOwnerListener {
    /// 绑定本机 Owner 通道并挂载受管进程树注册表。
    ///
    /// # Errors
    ///
    /// 端点冲突、权限不安全或底层绑定失败时返回 [`PlatformError`]。
    pub fn bind(
        endpoint: LocalOwnerEndpoint,
        registry: Arc<ManagedProcessRegistry>,
    ) -> Result<Self, PlatformError> {
        crate::paths::ensure_non_root_user()?;
        let owner_user_id = current_os_user_id()?;

        #[cfg(windows)]
        {
            let first_pipe =
                create_windows_named_pipe_instance(&endpoint.pipe_name, &owner_user_id, true)?;
            Ok(Self {
                endpoint,
                owner_user_id,
                registry,
                next_pipe: Some(first_pipe),
            })
        }

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            use std::os::unix::net::UnixListener;

            ensure_unix_secure_socket_dir(&endpoint.parent_dir)?;
            if endpoint.socket_path.exists() {
                let _ = std::fs::remove_file(&endpoint.socket_path);
            }
            let listener = UnixListener::bind(&endpoint.socket_path)
                .map_err(|err| PlatformError::io("绑定 Unix 本机 Owner 套接字", err))?;
            std::fs::set_permissions(
                &endpoint.socket_path,
                std::fs::Permissions::from_mode(0o600),
            )
            .map_err(|err| PlatformError::io("设置 Unix 套接字 0600 权限", err))?;

            Ok(Self {
                endpoint,
                owner_user_id,
                registry,
                listener,
            })
        }
    }

    /// 返回监听器绑定的端点引用。
    #[must_use]
    pub const fn endpoint(&self) -> &LocalOwnerEndpoint {
        &self.endpoint
    }

    /// 阻塞受理一条合法客户端连接，并在核验对端用户及非受管进程树后返回双工流。
    ///
    /// # Errors
    ///
    /// - 当对端属于非当前用户或属于受管子进程树时立即断开并返回 [`PlatformError::PeerRejected`]；
    /// - 底层监听 accept 或内核凭据查询失败时返回 [`PlatformError::Io`]。
    pub fn accept(&mut self) -> Result<(LocalOwnerStream, LocalPeerIdentity), PlatformError> {
        let stop = AtomicBool::new(false);
        self.accept_interruptible(&stop)?.ok_or_else(|| {
            PlatformError::io(
                "受理本机 Owner 通道连接",
                io::Error::new(io::ErrorKind::Interrupted, "监听器已停止"),
            )
        })
    }

    /// 可中断地受理一条合法客户端连接；当 `stop` 置位并被唤醒时返回 `Ok(None)`。
    ///
    /// - **Windows**：若 `next_pipe` 为空先补建等待实例再查 `stop`，并在 `ConnectNamedPipe`
    ///   返回（含 `ERROR_PIPE_CONNECTED` 与哑唤醒 `ERROR_NO_DATA`）后优先检查 `stop`，
    ///   若已置位则立即 `DisconnectNamedPipe` 且不预建下一实例直接返回 `Ok(None)`；
    /// - **Unix**：保持监听器标准阻塞语义兼容，使用 `libc::poll` 按 25 ms 轮询就绪（`EINTR` /
    ///   `WouldBlock` 重查 `stop` 后继续），每次 `accept()` 后显式清除 `O_NONBLOCK` 防止 macOS 继承。
    ///
    /// # Errors
    ///
    /// 对端身份被拒绝返回 [`PlatformError::PeerRejected`]，系统错误返回 [`PlatformError::Io`]。
    pub fn accept_interruptible(
        &mut self,
        stop: &AtomicBool,
    ) -> Result<Option<(LocalOwnerStream, LocalPeerIdentity)>, PlatformError> {
        #[cfg(windows)]
        {
            self.accept_interruptible_windows(stop)
        }
        #[cfg(unix)]
        {
            self.accept_interruptible_unix(stop)
        }
    }

    #[cfg(windows)]
    fn accept_interruptible_windows(
        &mut self,
        stop: &AtomicBool,
    ) -> Result<Option<(LocalOwnerStream, LocalPeerIdentity)>, PlatformError> {
        use windows_sys::Win32::Foundation::{ERROR_NO_DATA, ERROR_PIPE_CONNECTED, GetLastError};
        use windows_sys::Win32::System::Pipes::{
            ConnectNamedPipe, DisconnectNamedPipe, GetNamedPipeClientProcessId,
        };

        if stop.load(Ordering::Acquire) {
            return Ok(None);
        }
        let pipe = match self.next_pipe.take() {
            Some(existing) => existing,
            None => create_windows_named_pipe_instance(
                &self.endpoint.pipe_name,
                &self.owner_user_id,
                false,
            )?,
        };
        if stop.load(Ordering::Acquire) {
            return Ok(None);
        }

        // SAFETY: `pipe` 为合法的命名管道实例，以同步模式等待对端或停机哑唤醒连接。
        let ok = unsafe { ConnectNamedPipe(pipe.raw(), std::ptr::null_mut()) };
        if ok == 0 {
            // SAFETY: `ConnectNamedPipe` 刚返回 0，`GetLastError()` 获取线程最后错误码。
            let code = unsafe { GetLastError() };
            if stop.load(Ordering::Acquire)
                && (code == ERROR_PIPE_CONNECTED || code == ERROR_NO_DATA)
            {
                // SAFETY: 停机哑连接唤醒，立即断开并退出，不预建下一实例。
                unsafe {
                    DisconnectNamedPipe(pipe.raw());
                }
                return Ok(None);
            }
            if code != ERROR_PIPE_CONNECTED {
                return Err(PlatformError::io(
                    "等待 Windows 命名管道对端连接",
                    io::Error::from_raw_os_error(i32::try_from(code).unwrap_or(5)),
                ));
            }
        }

        if stop.load(Ordering::Acquire) {
            // SAFETY: 停机信号已置位，断开唤醒哑连接并返回 `Ok(None)`。
            unsafe {
                DisconnectNamedPipe(pipe.raw());
            }
            return Ok(None);
        }

        // 预先挂载下一个等待实例，避免后续正常连接空白窗口。
        if let Ok(next) =
            create_windows_named_pipe_instance(&self.endpoint.pipe_name, &self.owner_user_id, false)
        {
            self.next_pipe = Some(next);
        }

        let mut client_pid: u32 = 0;
        // SAFETY: 已建连管道句柄有效，`GetNamedPipeClientProcessId` 写入对端 PID。
        let pid_ok = unsafe { GetNamedPipeClientProcessId(pipe.raw(), &raw mut client_pid) };
        if pid_ok == 0 {
            let err = io::Error::last_os_error();
            // SAFETY: 核验失败立即断开连接并释放管道实例。
            unsafe {
                DisconnectNamedPipe(pipe.raw());
            }
            return Err(PlatformError::io("读取命名管道对端 PID", err));
        }

        let peer_sid = match read_windows_pid_sid(client_pid) {
            Ok(sid) => sid,
            Err(err) => {
                // SAFETY: 核验失败立即断开连接。
                unsafe {
                    DisconnectNamedPipe(pipe.raw());
                }
                return Err(err);
            }
        };
        let identity = LocalPeerIdentity {
            os_user_id: peer_sid,
            pid: client_pid,
        };
        if let Err(err) = verify_peer_identity(&identity, &self.owner_user_id, &self.registry) {
            // SAFETY: 拒绝非法或受管进程树对端并立即断开连接。
            unsafe {
                DisconnectNamedPipe(pipe.raw());
            }
            return Err(err);
        }

        Ok(Some((
            LocalOwnerStream {
                inner: WindowsPipeStream::Server(pipe),
            },
            identity,
        )))
    }

    #[cfg(unix)]
    fn accept_interruptible_unix(
        &mut self,
        stop: &AtomicBool,
    ) -> Result<Option<(LocalOwnerStream, LocalPeerIdentity)>, PlatformError> {
        use std::os::unix::io::AsRawFd;

        let fd = self.listener.as_raw_fd();
        loop {
            if stop.load(Ordering::Acquire) {
                return Ok(None);
            }
            let mut pfd = libc::pollfd {
                fd,
                events: libc::POLLIN,
                revents: 0,
            };
            // SAFETY: `pfd` 指向合法单元素栈结构，`fd` 来自存活的 `UnixListener`。
            let rc = unsafe { libc::poll(&raw mut pfd, 1, 25) };
            if rc < 0 {
                let err = io::Error::last_os_error();
                if err.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(PlatformError::io("轮询 Unix 本机通道监听套接字", err));
            }
            if rc == 0 {
                continue;
            }
            if stop.load(Ordering::Acquire) {
                return Ok(None);
            }

            match self.listener.accept() {
                Ok((stream, _)) => {
                    // 消除 macOS/BSD 潜在 `O_NONBLOCK` 继承，保证后续 `set_read_timeout` 正常阻塞。
                    stream
                        .set_nonblocking(false)
                        .map_err(|err| PlatformError::io("重置 Unix 对端流阻塞模式", err))?;
                    let identity = read_unix_peer_identity(&stream)?;
                    if let Err(err) =
                        verify_peer_identity(&identity, &self.owner_user_id, &self.registry)
                    {
                        drop(stream);
                        return Err(err);
                    }
                    return Ok(Some((LocalOwnerStream { stream }, identity)));
                }
                Err(err)
                    if matches!(
                        err.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                    ) => {}
                Err(err) => return Err(PlatformError::io("受理 Unix 本机通道连接", err)),
            }
        }
    }

    /// 置位停机标志并向本机通道发起一次受控唤醒，确保阻塞中的 `accept_interruptible` 及时退出。
    pub fn wake_for_shutdown(endpoint: &LocalOwnerEndpoint, stop: &AtomicBool) {
        stop.store(true, Ordering::Release);
        #[cfg(windows)]
        {
            // Windows `ConnectNamedPipe` 为同步阻塞等待，发起一次短连接随即断开唤醒之。
            let _ = LocalOwnerStream::connect(endpoint);
        }
        #[cfg(unix)]
        {
            let _ = endpoint;
        }
    }
}

#[cfg(unix)]
impl Drop for LocalOwnerListener {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.endpoint.socket_path);
    }
}

/// 本机 Owner 通道已核验双工流（实现同步 [`Read`] 与 [`Write`]）。
#[derive(Debug)]
pub struct LocalOwnerStream {
    #[cfg(windows)]
    inner: WindowsPipeStream,
    #[cfg(unix)]
    stream: std::os::unix::net::UnixStream,
}

/// 有界读取一帧，允许节点停机取消。
/// # Errors
/// 超时、连接关闭和取消返回 I/O 错误。
pub fn read_exact_with_timeout(
    stream: &mut LocalOwnerStream,
    mut buf: &mut [u8],
    timeout: Duration,
    stop_flag: &AtomicBool,
) -> io::Result<()> {
    let deadline = Instant::now()
        .checked_add(timeout)
        .ok_or(io::ErrorKind::InvalidInput)?;
    while !buf.is_empty() {
        if stop_flag.load(Ordering::Acquire) {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "取消通道读取"));
        }
        let rem = deadline.saturating_duration_since(Instant::now());
        if rem.is_zero() {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "通道读取超时"));
        }
        match stream.read_with_timeout(buf, rem.min(Duration::from_millis(50)))? {
            Some(0) => {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "对端提前断开连接",
                ));
            }
            Some(n) => {
                buf = &mut buf[n..];
            }
            None => {}
        }
    }
    Ok(())
}

impl LocalOwnerStream {
    /// 在测试中向操作系统核对本机连接所属的服务进程。
    ///
    /// # Errors
    /// 不是客户端连接、无法读取对端身份或 Unix 对端用户不匹配时返回错误。
    #[cfg(feature = "test-support")]
    pub fn test_server_pid(&self) -> Result<u32, PlatformError> {
        #[cfg(unix)]
        {
            let identity = read_unix_peer_identity(&self.stream)?;
            if identity.os_user_id != current_os_user_id()? {
                return Err(PlatformError::PeerRejected {
                    reason: "本机通道服务进程用户不匹配",
                });
            }
            Ok(identity.pid)
        }
        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawHandle as _;
            use windows_sys::Win32::System::Pipes::GetNamedPipeServerProcessId;
            let WindowsPipeStream::Client(file, _) = &self.inner else {
                return Err(PlatformError::InvalidPath {
                    context: "需要本机通道客户端",
                });
            };
            let mut id = 0;
            // SAFETY: 客户端仍持有管道句柄，id 是独立、可写的进程号缓冲区。
            if unsafe { GetNamedPipeServerProcessId(file.as_raw_handle(), &raw mut id) } == 0 {
                return Err(PlatformError::io(
                    "读取管道服务进程编号",
                    io::Error::last_os_error(),
                ));
            }
            Ok(id)
        }
    }

    /// 有界写入一帧。Windows 首次写入后保持非阻塞模式，后续使用 `read_with_timeout`。
    /// # Errors
    /// 写入失败、到期或取消均须丢弃连接，不能重发可能已写出的前缀。
    pub fn write_client_until(
        &mut self,
        bytes: &[u8],
        end: Instant,
        stop: &AtomicBool,
    ) -> io::Result<()> {
        self.write_until(bytes, end, stop)
    }
    /// 短连接双端有界写。Windows 不调用等待对端消费的同步刷新。
    /// # Errors
    /// 到期、取消或写入失败时调用者必须丢弃连接。
    pub fn write_until(
        &mut self,
        mut bytes: &[u8],
        end: std::time::Instant,
        stop: &AtomicBool,
    ) -> io::Result<()> {
        self.enable_nonblocking()?;
        let result = (|| {
            while !bytes.is_empty() {
                if stop.load(Ordering::Acquire) {
                    return Err(io::ErrorKind::Interrupted.into());
                }
                let rem = end.saturating_duration_since(std::time::Instant::now());
                if rem.is_zero() {
                    return Err(io::ErrorKind::TimedOut.into());
                }
                let written = self.write_window(bytes)?;
                if written != 0 {
                    bytes = &bytes[written..];
                    continue;
                }
                #[cfg(windows)]
                std::thread::sleep(rem.min(Duration::from_millis(5)));
                #[cfg(unix)]
                self.wait_for_writable(end)?;
            }
            Ok(())
        })();
        #[cfg(unix)]
        self.set_pipe_nonblocking(false)?;
        result
    }

    /// 帧泵单次推进至多 32 KiB。返回零表示尚无进展，原偏移留给调用方。
    /// 背压时最多等一个短轮转，写出的前缀不能重发。Windows 后续使用 `read_with_timeout`。
    ///
    /// # Errors
    /// 连接或模式切换失败时应丢弃连接。
    pub fn write_chunk(&mut self, bytes: &[u8], wait: Duration) -> io::Result<usize> {
        self.enable_nonblocking()?;
        let result = self.write_window(bytes);
        #[cfg(unix)]
        self.set_pipe_nonblocking(false)?;
        let written = result?;
        if written == 0 && !wait.is_zero() && !bytes.is_empty() {
            #[cfg(unix)]
            self.wait_for_writable(Instant::now() + wait.min(Duration::from_millis(5)))?;
            #[cfg(windows)]
            std::thread::sleep(wait.min(Duration::from_millis(5)));
        }
        Ok(written)
    }

    fn enable_nonblocking(&mut self) -> io::Result<()> {
        #[cfg(windows)]
        if !matches!(self.inner, WindowsPipeStream::Client(_, true)) {
            self.set_pipe_nonblocking(true)?;
            if let WindowsPipeStream::Client(_, enabled) = &mut self.inner {
                *enabled = true;
            }
        }
        #[cfg(unix)]
        self.set_pipe_nonblocking(true)?;
        Ok(())
    }

    fn write_window(&mut self, bytes: &[u8]) -> io::Result<usize> {
        // 非阻塞字节管道可能在整个写请求放不下时返回零。
        let window = &bytes[..bytes.len().min(32 * 1024)];
        match self.write(window) {
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) =>
            {
                Ok(0)
            }
            result => result,
        }
    }

    // 小发送缓冲会频繁写满。等到可写立即继续，同时定期回到写循环检查取消和总期限。
    #[cfg(unix)]
    fn wait_for_writable(&self, end: Instant) -> io::Result<()> {
        use std::os::fd::AsRawFd;

        let mut fd = libc::pollfd {
            fd: self.stream.as_raw_fd(),
            events: libc::POLLOUT,
            revents: 0,
        };
        let remaining = end.saturating_duration_since(Instant::now());
        let wait_ms = i32::try_from(remaining.as_millis().min(5)).unwrap_or(5);
        // SAFETY: fd 指向一个有效的栈上 pollfd，借用期间 UnixStream 持有描述符。
        if unsafe { libc::poll(&raw mut fd, 1, wait_ms) } < 0 {
            let err = io::Error::last_os_error();
            if err.kind() != io::ErrorKind::Interrupted {
                return Err(err);
            }
        }
        Ok(())
    }

    #[cfg(unix)]
    fn set_pipe_nonblocking(&self, enabled: bool) -> io::Result<()> {
        self.stream.set_nonblocking(enabled)
    }

    #[cfg(windows)]
    fn set_pipe_nonblocking(&self, enabled: bool) -> io::Result<()> {
        use std::os::windows::io::AsRawHandle as _;
        use windows_sys::Win32::System::Pipes::{PIPE_NOWAIT, PIPE_WAIT, SetNamedPipeHandleState};
        let handle = match &self.inner {
            WindowsPipeStream::Client(file, _) => file.as_raw_handle(),
            WindowsPipeStream::Server(pipe) => pipe.raw(),
        };
        let mode = if enabled { PIPE_NOWAIT } else { PIPE_WAIT };
        // SAFETY: 文件在系统调用期间持有有效句柄，mode 为有效字节管道模式，两个可选参数为空。
        if unsafe {
            SetNamedPipeHandleState(handle, &raw const mode, std::ptr::null(), std::ptr::null())
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// 从客户端连接到指定本机 Owner 通道端点。
    ///
    /// # Errors
    ///
    /// 目标通道不存在、无权限或连接失败时返回 [`PlatformError::Io`]。
    pub fn connect(endpoint: &LocalOwnerEndpoint) -> Result<Self, PlatformError> {
        Self::connect_with_busy_retry(endpoint, Duration::from_millis(200))
    }

    /// 执行一次非阻塞忙等探测连接（不进行内部重试，重试退避交由上层附着循环控制）。
    ///
    /// # Errors
    ///
    /// 端点不存在或当前忙/不可用时返回 [`PlatformError::Io`]。
    pub fn try_connect(endpoint: &LocalOwnerEndpoint) -> Result<Self, PlatformError> {
        Self::connect_with_busy_retry(endpoint, Duration::ZERO)
    }

    fn connect_with_busy_retry(
        endpoint: &LocalOwnerEndpoint,
        busy_retry: Duration,
    ) -> Result<Self, PlatformError> {
        #[cfg(windows)]
        {
            use std::time::Instant;
            use windows_sys::Win32::Foundation::ERROR_PIPE_BUSY;

            let busy_code = i32::try_from(ERROR_PIPE_BUSY).unwrap_or(231);
            let deadline = Instant::now() + busy_retry;
            loop {
                match std::fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open(&endpoint.pipe_name)
                {
                    Ok(file) => {
                        return Ok(Self {
                            inner: WindowsPipeStream::Client(file, false),
                        });
                    }
                    Err(err)
                        if err.raw_os_error() == Some(busy_code) && Instant::now() < deadline =>
                    {
                        std::thread::sleep(
                            deadline
                                .saturating_duration_since(Instant::now())
                                .min(Duration::from_millis(5)),
                        );
                    }
                    Err(err) => {
                        return Err(PlatformError::io("连接 Windows 本机 Owner 管道", err));
                    }
                }
            }
        }

        #[cfg(unix)]
        {
            let stream = unix_connect::connect(&endpoint.socket_path, busy_retry)
                .map_err(|err| PlatformError::io("连接 Unix 本机 Owner 套接字", err))?;
            Ok(Self { stream })
        }
    }

    /// 非阻塞探测本机通道当前是否已有可读字节或已发生断开。
    ///
    /// 返回 `Ok(true)` 表示有入站数据可读或管道已断开（应进入有界读取路径处理完整帧或识别 EOF）；
    /// 返回 `Ok(false)` 表示当前无入站字节到达。
    ///
    /// # Errors
    ///
    /// 底层系统探测调用失败时返回 [`io::Error`]。
    pub fn has_pending_read_or_eof(&self) -> io::Result<bool> {
        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawHandle;
            use windows_sys::Win32::Foundation::{
                ERROR_BROKEN_PIPE, ERROR_PIPE_NOT_CONNECTED, HANDLE,
            };
            use windows_sys::Win32::System::Pipes::PeekNamedPipe;

            let raw_handle: HANDLE = match &self.inner {
                WindowsPipeStream::Server(pipe) => pipe.raw(),
                WindowsPipeStream::Client(file, _) => file.as_raw_handle() as HANDLE,
            };
            let mut avail: u32 = 0;
            // SAFETY: `raw_handle` 为有效存活的命名管道句柄，仅非阻塞窥探可用字节数。
            let ok = unsafe {
                PeekNamedPipe(
                    raw_handle,
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null_mut(),
                    &raw mut avail,
                    std::ptr::null_mut(),
                )
            };
            if ok == 0 {
                let err = io::Error::last_os_error();
                let raw = err.raw_os_error().unwrap_or(0);
                if raw == i32::try_from(ERROR_BROKEN_PIPE).unwrap_or(109)
                    || raw == i32::try_from(ERROR_PIPE_NOT_CONNECTED).unwrap_or(233)
                {
                    return Ok(true);
                }
                return Err(err);
            }
            Ok(avail > 0)
        }

        #[cfg(unix)]
        {
            use std::os::unix::io::AsRawFd;

            let mut pfd = libc::pollfd {
                fd: self.stream.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            // SAFETY: `pfd` 为有效栈上结构，`fd` 来自存活的 `UnixStream`，0 ms 非阻塞探测。
            let rc = unsafe { libc::poll(&raw mut pfd, 1, 0) };
            if rc < 0 {
                let err = io::Error::last_os_error();
                if err.kind() == io::ErrorKind::Interrupted {
                    return Ok(false);
                }
                return Err(err);
            }
            Ok(rc > 0)
        }
    }

    /// 在最多 `timeout` 时长内等待并读取数据：
    /// - 有可读字节时立即读取并返回 `Ok(Some(n))`（`n == 0` 表示对端已正常关闭 EOF）；
    /// - 超时仍无数据到达时返回 `Ok(None)`，**不会阻塞同连接上的后续下行写入**。
    ///
    /// # Errors
    ///
    /// 底层管道或套接字 I/O 错误时返回 [`io::Error`]。
    pub fn read_with_timeout(
        &mut self,
        buf: &mut [u8],
        timeout: Duration,
    ) -> io::Result<Option<usize>> {
        if buf.is_empty() {
            return Ok(Some(0));
        }

        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawHandle;
            use std::time::Instant;
            use windows_sys::Win32::Foundation::{
                ERROR_BROKEN_PIPE, ERROR_PIPE_NOT_CONNECTED, HANDLE,
            };
            use windows_sys::Win32::System::Pipes::PeekNamedPipe;

            let deadline = Instant::now() + timeout;
            loop {
                let raw_handle: HANDLE = match &self.inner {
                    WindowsPipeStream::Server(pipe) => pipe.raw(),
                    WindowsPipeStream::Client(file, _) => file.as_raw_handle() as HANDLE,
                };
                let mut avail: u32 = 0;
                // SAFETY: `raw_handle` 为有效存活的命名管道句柄，仅非阻塞窥探可用字节数。
                let ok = unsafe {
                    PeekNamedPipe(
                        raw_handle,
                        std::ptr::null_mut(),
                        0,
                        std::ptr::null_mut(),
                        &raw mut avail,
                        std::ptr::null_mut(),
                    )
                };
                if ok == 0 {
                    let err = io::Error::last_os_error();
                    let raw = err.raw_os_error().unwrap_or(0);
                    if raw == i32::try_from(ERROR_BROKEN_PIPE).unwrap_or(109)
                        || raw == i32::try_from(ERROR_PIPE_NOT_CONNECTED).unwrap_or(233)
                    {
                        return Ok(Some(0));
                    }
                    return Err(err);
                }
                if avail > 0 {
                    let n = self.read(buf)?;
                    return Ok(Some(n));
                }

                let now = Instant::now();
                if now >= deadline {
                    return Ok(None);
                }
                let step = deadline
                    .saturating_duration_since(now)
                    .min(Duration::from_millis(5));
                std::thread::sleep(step);
            }
        }

        #[cfg(unix)]
        {
            use std::os::unix::io::AsRawFd;
            use std::time::Instant;

            let fd = self.stream.as_raw_fd();
            let deadline = Instant::now() + timeout;
            loop {
                let remaining = deadline.saturating_duration_since(Instant::now());
                let wait_ms = if remaining.is_zero() {
                    0
                } else {
                    i32::try_from(remaining.as_millis().max(1)).unwrap_or(i32::MAX)
                };
                let mut pfd = libc::pollfd {
                    fd,
                    events: libc::POLLIN,
                    revents: 0,
                };
                // SAFETY: `pfd` 为有效栈上结构，`fd` 来自存活的 `UnixStream`。
                let rc = unsafe { libc::poll(&raw mut pfd, 1, wait_ms) };
                if rc < 0 {
                    let err = io::Error::last_os_error();
                    if err.kind() == io::ErrorKind::Interrupted && Instant::now() < deadline {
                        continue;
                    }
                    return Err(err);
                }
                if rc == 0 {
                    return Ok(None);
                }
                match self.stream.read(buf) {
                    Ok(n) => return Ok(Some(n)),
                    Err(err)
                        if matches!(
                            err.kind(),
                            io::ErrorKind::Interrupted
                                | io::ErrorKind::WouldBlock
                                | io::ErrorKind::TimedOut
                        ) =>
                    {
                        if Instant::now() >= deadline {
                            return Ok(None);
                        }
                    }
                    Err(err) => return Err(err),
                }
            }
        }
    }
}

impl Read for LocalOwnerStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        #[cfg(windows)]
        {
            self.inner.read(buf)
        }
        #[cfg(unix)]
        {
            self.stream.read(buf)
        }
    }
}

impl Write for LocalOwnerStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        #[cfg(windows)]
        {
            self.inner.write(buf)
        }
        #[cfg(unix)]
        {
            self.stream.write(buf)
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        #[cfg(windows)]
        {
            self.inner.flush()
        }
        #[cfg(unix)]
        {
            self.stream.flush()
        }
    }
}

// ================================ Windows 辅助实现 ================================

#[cfg(windows)]
#[derive(Debug)]
struct OwnedPipeHandle(windows_sys::Win32::Foundation::HANDLE);

#[cfg(windows)]
// SAFETY: 命名管道句柄可在线程间传递，生命周期由单一所有者掌控。
unsafe impl Send for OwnedPipeHandle {}
#[cfg(windows)]
// SAFETY: 同步所有权唯一；读写与断开仅经 `&mut` 或唯一 `Drop` 执行。
unsafe impl Sync for OwnedPipeHandle {}

#[cfg(windows)]
impl OwnedPipeHandle {
    const fn raw(&self) -> windows_sys::Win32::Foundation::HANDLE {
        self.0
    }
}

#[cfg(windows)]
impl Drop for OwnedPipeHandle {
    fn drop(&mut self) {
        // SAFETY: `OwnedPipeHandle` 仅包裹有效的非空命名管道句柄；
        // 正常连接析构直接 `CloseHandle`，避免 `DisconnectNamedPipe` 丢弃客户端尚未读完的尾帧缓冲
        //（准入拦截路径已在各自错误分支显式调用 `DisconnectNamedPipe`）。
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

#[cfg(windows)]
#[derive(Debug)]
enum WindowsPipeStream {
    Server(OwnedPipeHandle),
    Client(std::fs::File, bool),
}

#[cfg(windows)]
impl Read for WindowsPipeStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Server(pipe) => {
                use windows_sys::Win32::Foundation::ERROR_BROKEN_PIPE;
                use windows_sys::Win32::Storage::FileSystem::ReadFile;

                let to_read = u32::try_from(buf.len()).unwrap_or(u32::MAX);
                let mut read_bytes: u32 = 0;
                // SAFETY: `pipe` 为有效已建连命名管道句柄，`buf` 为合法可写切片。
                let ok = unsafe {
                    ReadFile(
                        pipe.raw(),
                        buf.as_mut_ptr(),
                        to_read,
                        &raw mut read_bytes,
                        std::ptr::null_mut(),
                    )
                };
                if ok != 0 {
                    Ok(usize::try_from(read_bytes).unwrap_or(0))
                } else {
                    let err = io::Error::last_os_error();
                    if err.raw_os_error() == Some(i32::try_from(ERROR_BROKEN_PIPE).unwrap_or(109)) {
                        Ok(0)
                    } else {
                        Err(err)
                    }
                }
            }
            Self::Client(file, _) => file.read(buf),
        }
    }
}

#[cfg(windows)]
impl Write for WindowsPipeStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Self::Server(pipe) => {
                use windows_sys::Win32::Storage::FileSystem::WriteFile;

                let to_write = u32::try_from(buf.len()).unwrap_or(u32::MAX);
                let mut written: u32 = 0;
                // SAFETY: `pipe` 为有效命名管道句柄，`buf` 指针在本次调用内保持有效。
                let ok = unsafe {
                    WriteFile(
                        pipe.raw(),
                        buf.as_ptr(),
                        to_write,
                        &raw mut written,
                        std::ptr::null_mut(),
                    )
                };
                if ok != 0 {
                    Ok(usize::try_from(written).unwrap_or(0))
                } else {
                    Err(io::Error::last_os_error())
                }
            }
            Self::Client(file, _) => file.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Server(pipe) => {
                use windows_sys::Win32::Storage::FileSystem::FlushFileBuffers;

                // SAFETY: `pipe` 为有效命名管道句柄，`FlushFileBuffers` 确保对端读走已写入缓冲字节。
                let ok = unsafe { FlushFileBuffers(pipe.raw()) };
                if ok != 0 {
                    Ok(())
                } else {
                    Err(io::Error::last_os_error())
                }
            }
            Self::Client(file, _) => file.flush(),
        }
    }
}

#[cfg(windows)]
struct LocalFreeGuard<T>(*mut T);

#[cfg(windows)]
impl<T> Drop for LocalFreeGuard<T> {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: 指针由 Win32 安全描述符/SID 转换函数通过 LocalAlloc 分配。
            unsafe {
                windows_sys::Win32::Foundation::LocalFree(self.0.cast());
            }
        }
    }
}

#[cfg(windows)]
fn create_windows_named_pipe_instance(
    pipe_name: &str,
    owner_sid: &str,
    first_instance: bool,
) -> Result<OwnedPipeHandle, PlatformError> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{FALSE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
    };
    use windows_sys::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX,
    };
    use windows_sys::Win32::System::Pipes::{
        CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE,
        PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
    };

    let mut name_wide: Vec<u16> = OsStr::new(pipe_name).encode_wide().collect();
    name_wide.push(0);

    let sddl = format!("D:P(A;;GA;;;{owner_sid})");
    let mut sddl_wide: Vec<u16> = OsStr::new(&sddl).encode_wide().collect();
    sddl_wide.push(0);

    let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    // SAFETY: `sddl_wide` 为合法 SDDL 字符串，`sd` 由 Win32 分配并受 `LocalFreeGuard` 释放。
    let sd_ok = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl_wide.as_ptr(),
            SDDL_REVISION_1,
            &raw mut sd,
            std::ptr::null_mut(),
        )
    };
    if sd_ok == 0 {
        return Err(PlatformError::io(
            "构造 Windows 命名管道安全描述符",
            io::Error::last_os_error(),
        ));
    }
    let _sd_guard = LocalFreeGuard(sd);

    let sa = SECURITY_ATTRIBUTES {
        nLength: u32::try_from(std::mem::size_of::<SECURITY_ATTRIBUTES>()).unwrap_or(24),
        lpSecurityDescriptor: sd,
        bInheritHandle: FALSE,
    };

    let mut open_mode = PIPE_ACCESS_DUPLEX;
    if first_instance {
        open_mode |= FILE_FLAG_FIRST_PIPE_INSTANCE;
    }
    let pipe_mode = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;

    // SAFETY: 仅首次绑定启用 `FILE_FLAG_FIRST_PIPE_INSTANCE` 防同名抢注，启用 `PIPE_REJECT_REMOTE_CLIENTS`。
    let raw = unsafe {
        CreateNamedPipeW(
            name_wide.as_ptr(),
            open_mode,
            pipe_mode,
            PIPE_UNLIMITED_INSTANCES,
            64 * 1024,
            64 * 1024,
            0,
            &raw const sa,
        )
    };
    if raw.is_null() || raw == INVALID_HANDLE_VALUE {
        return Err(PlatformError::io(
            "创建 Windows 命名管道实例",
            io::Error::last_os_error(),
        ));
    }
    Ok(OwnedPipeHandle(raw))
}

#[cfg(windows)]
struct OwnedWinHandle(windows_sys::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl Drop for OwnedWinHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: 仅关闭有效且由本守卫持有的 Win32 句柄。
            unsafe {
                windows_sys::Win32::Foundation::CloseHandle(self.0);
            }
        }
    }
}

#[cfg(windows)]
fn read_windows_pid_sid(pid: u32) -> Result<String, PlatformError> {
    use windows_sys::Win32::Foundation::FALSE;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

    // SAFETY: 使用最小只读权限打开对端进程并由 `OwnedWinHandle` 释放。
    let raw_proc = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid) };
    if raw_proc.is_null() {
        return Err(PlatformError::io(
            "打开命名管道对端进程查询身份",
            io::Error::last_os_error(),
        ));
    }
    let proc_guard = OwnedWinHandle(raw_proc);
    read_windows_process_sid(proc_guard.0)
}

#[cfg(windows)]
fn read_windows_process_sid(
    proc_handle: windows_sys::Win32::Foundation::HANDLE,
) -> Result<String, PlatformError> {
    use windows_sys::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, GetLastError, HANDLE};
    use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
    use windows_sys::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser};
    use windows_sys::Win32::System::Threading::OpenProcessToken;

    let mut token: HANDLE = std::ptr::null_mut();
    // SAFETY: `proc_handle` 有效，`TOKEN_QUERY` 只读查询。
    let ok = unsafe { OpenProcessToken(proc_handle, TOKEN_QUERY, &raw mut token) };
    if ok == 0 {
        return Err(PlatformError::io(
            "打开进程访问令牌",
            io::Error::last_os_error(),
        ));
    }
    let _token_guard = OwnedWinHandle(token);

    let mut needed: u32 = 0;
    // SAFETY: 首次调用探测 `TokenUser` 所需字节长度。
    unsafe {
        GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &raw mut needed);
        if GetLastError() != ERROR_INSUFFICIENT_BUFFER || needed == 0 {
            return Err(PlatformError::io(
                "查询进程令牌 TokenUser 长度",
                io::Error::last_os_error(),
            ));
        }
    }

    let mut buf = vec![0_u8; usize::try_from(needed).unwrap_or(128)];
    // SAFETY: `buf` 满足上一步返回的字节数且按系统要求读取 `TOKEN_USER`。
    let info_ok = unsafe {
        GetTokenInformation(
            token,
            TokenUser,
            buf.as_mut_ptr().cast::<core::ffi::c_void>(),
            needed,
            &raw mut needed,
        )
    };
    if info_ok == 0 {
        return Err(PlatformError::io(
            "读取进程令牌 TokenUser",
            io::Error::last_os_error(),
        ));
    }

    // SAFETY: `GetTokenInformation(TokenUser)` 在缓冲区起始处写入 `TOKEN_USER`。
    let token_user = unsafe { std::ptr::read_unaligned(buf.as_ptr().cast::<TOKEN_USER>()) };
    let mut sid_wide: *mut u16 = std::ptr::null_mut();
    // SAFETY: `token_user.User.Sid` 指向 `buf` 内有效 SID，`ConvertSidToStringSidW` 分配字符串由 `LocalFreeGuard` 释放。
    let str_ok = unsafe { ConvertSidToStringSidW(token_user.User.Sid, &raw mut sid_wide) };
    if str_ok == 0 || sid_wide.is_null() {
        return Err(PlatformError::io(
            "转换用户 SID 字符串",
            io::Error::last_os_error(),
        ));
    }
    let _sid_guard = LocalFreeGuard(sid_wide);

    let mut len = 0_usize;
    // SAFETY: `ConvertSidToStringSidW` 保证返回合法 NUL 结尾 UTF-16 字符串。
    unsafe {
        while *sid_wide.add(len) != 0 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(sid_wide, len);
        Ok(String::from_utf16_lossy(slice))
    }
}

// ================================ Unix 辅助实现 ================================

#[cfg(unix)]
fn ensure_unix_secure_socket_dir(dir: &Path) -> Result<(), PlatformError> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    // SAFETY: `geteuid()` 为只读 POSIX 调用。
    let current_uid = unsafe { libc::geteuid() };

    if !dir.exists() {
        std::fs::create_dir_all(dir)
            .map_err(|err| PlatformError::io("创建 Unix 本机通道短目录", err))?;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
            .map_err(|err| PlatformError::io("设置 Unix 短目录 0700 权限", err))?;
    }

    // 仅检验目标子目录自身，避免向上误判 macOS `/tmp -> /private/tmp` 系统符号链接。
    let meta = std::fs::symlink_metadata(dir)
        .map_err(|err| PlatformError::io("检查 Unix 短目录元数据", err))?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(PlatformError::PeerRejected {
            reason: "Unix 本机通道目录不得为符号链接",
        });
    }
    if meta.uid() != current_uid {
        return Err(PlatformError::PeerRejected {
            reason: "Unix 本机通道目录属主与当前用户不符",
        });
    }
    if (meta.permissions().mode() & 0o077) != 0 {
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
            .map_err(|err| PlatformError::io("收紧 Unix 短目录 0700 权限", err))?;
    }
    Ok(())
}

#[cfg(unix)]
fn read_unix_peer_identity(
    stream: &std::os::unix::net::UnixStream,
) -> Result<LocalPeerIdentity, PlatformError> {
    use std::os::unix::io::AsRawFd;

    let fd = stream.as_raw_fd();

    #[cfg(target_os = "linux")]
    {
        // SAFETY: `ucred` 为纯 POD C 结构体，全零初始化后由 `SO_PEERCRED` 填充。
        let mut cred: libc::ucred = unsafe { std::mem::zeroed() };
        let mut len = libc::socklen_t::try_from(std::mem::size_of::<libc::ucred>()).unwrap_or(12);
        // SAFETY: `fd` 为存活的 `UnixStream`，`cred` 对齐且长度匹配 `len`。
        let rc = unsafe {
            libc::getsockopt(
                fd,
                libc::SOL_SOCKET,
                libc::SO_PEERCRED,
                (&raw mut cred).cast::<libc::c_void>(),
                &raw mut len,
            )
        };
        if rc != 0 {
            return Err(PlatformError::io(
                "读取 Linux SO_PEERCRED 对端凭据",
                io::Error::last_os_error(),
            ));
        }
        let pid = u32::try_from(cred.pid).unwrap_or(0);
        Ok(LocalPeerIdentity {
            os_user_id: cred.uid.to_string(),
            pid,
        })
    }

    #[cfg(target_os = "macos")]
    {
        let mut peer_user_id: libc::uid_t = 0;
        let mut peer_group_id: libc::gid_t = 0;
        // SAFETY: `fd` 为已连接 Unix Domain Socket，读取对端有效 UID/GID。
        let getpeereid_rc =
            unsafe { libc::getpeereid(fd, &raw mut peer_user_id, &raw mut peer_group_id) };
        if getpeereid_rc != 0 {
            return Err(PlatformError::io(
                "读取 macOS getpeereid 对端用户",
                io::Error::last_os_error(),
            ));
        }
        let mut peer_pid: libc::pid_t = 0;
        let mut len = libc::socklen_t::try_from(std::mem::size_of::<libc::pid_t>()).unwrap_or(4);
        // SAFETY: `LOCAL_PEERPID` 返回对端真实 PID。
        let sockopt_rc = unsafe {
            libc::getsockopt(
                fd,
                libc::SOL_LOCAL,
                libc::LOCAL_PEERPID,
                (&raw mut peer_pid).cast::<libc::c_void>(),
                &raw mut len,
            )
        };
        if sockopt_rc != 0 {
            return Err(PlatformError::io(
                "读取 macOS LOCAL_PEERPID 对端进程标识",
                io::Error::last_os_error(),
            ));
        }
        Ok(LocalPeerIdentity {
            os_user_id: peer_user_id.to_string(),
            pid: u32::try_from(peer_pid).unwrap_or(0),
        })
    }
}

/// 根据对端进程标识查询并返回规范化的物理可执行文件路径（用于本机桌面核验）。
///
/// - **Windows**：`OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` + `QueryFullProcessImageNameW`；
/// - **Linux**：读取 `/proc/{pid}/exe` 符号链接；
/// - **macOS**：`libc::proc_pidpath`。
///
/// 统一经 [`canonicalize_workspace_path`] 去除前缀与符号链接差异。
///
/// # Errors
///
/// - `pid == 0` 返回 [`PlatformError::InvalidPath`]；
/// - 进程不存在、已退出、权限不足或路径规范化失败时返回 [`PlatformError`]。
pub fn resolve_peer_executable_path(pid: u32) -> Result<PathBuf, PlatformError> {
    if pid == 0 {
        return Err(PlatformError::InvalidPath {
            context: "查询对端可执行文件路径时进程标识不能为 0",
        });
    }
    let image = read_process_image_path(pid)
        .map_err(|err| PlatformError::io("查询对端进程可执行文件路径", err))?;
    canonicalize_workspace_path(&image)
}

#[cfg(windows)]
fn read_process_image_path(pid: u32) -> io::Result<PathBuf> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::Foundation::FALSE;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    };

    // SAFETY: 使用最小只读权限打开指定 PID，句柄由 `OwnedWinHandle` 自动关闭。
    let raw_proc = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid) };
    if raw_proc.is_null() {
        return Err(io::Error::last_os_error());
    }
    let proc_guard = OwnedWinHandle(raw_proc);
    let mut len = 32_768_u32;
    let mut image = vec![0_u16; len as usize];
    // SAFETY: `proc_guard.0` 有效，`image` 可写且 `len` 指向缓冲容量。
    let ok =
        unsafe { QueryFullProcessImageNameW(proc_guard.0, 0, image.as_mut_ptr(), &raw mut len) };
    if ok == 0 || len == 0 {
        return Err(io::Error::last_os_error());
    }
    image.truncate(len as usize);
    Ok(PathBuf::from(OsString::from_wide(&image)))
}

#[cfg(target_os = "linux")]
fn read_process_image_path(pid: u32) -> io::Result<PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/exe"))
}

#[cfg(target_os = "macos")]
fn read_process_image_path(pid: u32) -> io::Result<PathBuf> {
    use std::ffi::{CStr, OsStr};
    use std::os::unix::ffi::OsStrExt;

    let pid = i32::try_from(pid).map_err(io::Error::other)?;
    let mut image = vec![0_u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    let len = u32::try_from(image.len()).map_err(io::Error::other)?;
    // SAFETY: `image` 可写且长度不少于 `len` 字节，`proc_pidpath` 仅按 PID 写入 NUL 结尾路径。
    if unsafe { libc::proc_pidpath(pid, image.as_mut_ptr().cast(), len) } <= 0 {
        return Err(io::Error::last_os_error());
    }
    let path = CStr::from_bytes_until_nul(&image).map_err(io::Error::other)?;
    Ok(PathBuf::from(OsStr::from_bytes(path.to_bytes())))
}

fn data_dir_short_hash(data_dir: &Path) -> Result<u64, PlatformError> {
    if data_dir.as_os_str().is_empty() {
        return Err(PlatformError::InvalidPath {
            context: "派生本机通道端点时数据目录不能为空",
        });
    }
    Ok(fnv1a_64(data_dir.to_string_lossy().as_bytes()))
}

const fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut idx = 0;
    while idx < bytes.len() {
        hash ^= bytes[idx] as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
        idx += 1;
    }
    hash
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    #[cfg(unix)]
    use std::fs;
    use std::time::{Duration, Instant};

    use super::*;
    use crate::process::{ManagedProcessSpec, ProcessStdio};

    const HELPER_ENDPOINT_ENV: &str = "AURIGA_TEST_IPC_ENDPOINT";
    const HELPER_MODE_ENV: &str = "AURIGA_TEST_IPC_MODE";

    fn unique_tag(prefix: &str) -> String {
        let id = crate::random::generate_host_boot_id().unwrap_or(1);
        format!("{prefix}-{:08x}", id & 0xffff_ffff)
    }

    #[cfg(unix)]
    #[test]
    fn npkg_008_connected_stream_is_blocking_and_not_inherited() {
        use std::os::fd::AsRawFd;

        let endpoint = LocalOwnerEndpoint::from_tag(&unique_tag("connected")).unwrap();
        let _server =
            LocalOwnerListener::bind(endpoint.clone(), ManagedProcessRegistry::new()).unwrap();
        let stream = LocalOwnerStream::try_connect(&endpoint).unwrap();
        let fd = stream.stream.as_raw_fd();
        // SAFETY: stream 保持描述符有效。两个只读查询均不需要第三参数。
        let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
        let descriptor = unsafe { libc::fcntl(fd, libc::F_GETFD) };
        assert!(flags >= 0 && descriptor >= 0);
        assert_eq!(flags & libc::O_NONBLOCK, 0);
        assert_ne!(descriptor & libc::FD_CLOEXEC, 0);
        #[cfg(feature = "test-support")]
        assert_eq!(stream.test_server_pid().unwrap(), std::process::id());
    }

    // 监听者持有端点却不接收。旧实现即使调用 try_connect 也会停在 connect(2)。
    #[cfg(unix)]
    #[test]
    fn npkg_008_full_local_queue_respects_both_connect_budgets() {
        use std::os::fd::AsRawFd;
        use std::sync::mpsc;

        let endpoint = LocalOwnerEndpoint::from_tag(&unique_tag("busy")).unwrap();
        let server =
            LocalOwnerListener::bind(endpoint.clone(), ManagedProcessRegistry::new()).unwrap();
        // SAFETY: 只缩小本次私有 Unix 监听器的队列，调用期间文件描述符有效。
        assert_eq!(unsafe { libc::listen(server.listener.as_raw_fd(), 1) }, 0);
        let (report, receive) = mpsc::sync_channel(1);
        let _worker = std::thread::spawn(move || {
            let mut held = Vec::new();
            for _ in 0..16 {
                let Ok(stream) = LocalOwnerStream::try_connect(&endpoint) else {
                    break;
                };
                held.push(stream);
            }
            let busy = LocalOwnerStream::connect(&endpoint).is_err();
            let _ = report.send((held.len(), busy));
        });
        let result = receive.recv_timeout(Duration::from_secs(2));
        drop(server);
        if result.is_err() {
            // 释放队列，让旧版阻塞的调用也有机会自行返回。
            let _ = receive.recv_timeout(Duration::from_secs(1));
        }
        let (accepted, busy) = result.expect("local connect exceeded deadline");
        assert!((1..16).contains(&accepted) && busy);
    }

    #[test]
    fn ipc_client_helper_anchor() {
        let Ok(mode) = std::env::var(HELPER_MODE_ENV) else {
            return;
        };
        let Ok(ep_raw) = std::env::var(HELPER_ENDPOINT_ENV) else {
            std::process::exit(2);
        };
        #[cfg(windows)]
        let endpoint = LocalOwnerEndpoint {
            pipe_name: ep_raw.clone(),
        };
        #[cfg(unix)]
        let endpoint = {
            let path = PathBuf::from(&ep_raw);
            let parent = path
                .parent()
                .map_or_else(|| PathBuf::from("/tmp"), Path::to_path_buf);
            LocalOwnerEndpoint {
                socket_path: path,
                parent_dir: parent,
            }
        };

        match mode.as_str() {
            "ping" => {
                let Ok(mut stream) = LocalOwnerStream::connect(&endpoint) else {
                    std::process::exit(10);
                };
                if stream.write_all(b"PING").is_err() || stream.flush().is_err() {
                    std::process::exit(11);
                }
                let mut reply = [0_u8; 4];
                if stream.read_exact(&mut reply).is_err() || &reply != b"PONG" {
                    std::process::exit(12);
                }
                std::process::exit(0);
            }
            "managed_connect" => {
                // 受管子进程（及可能的孙进程）尝试接入本机 Owner 通道并读取：必须被服务端关闭拒绝。
                match LocalOwnerStream::connect(&endpoint) {
                    Err(_) => std::process::exit(0),
                    Ok(mut stream) => {
                        let _ = stream.write_all(b"PING");
                        let mut buf = [0_u8; 4];
                        if stream.read_exact(&mut buf).is_err() {
                            std::process::exit(0);
                        }
                        // 如果居然读到了 PONG 说明未被拦截！
                        std::process::exit(99);
                    }
                }
            }
            "managed_grandchild_connect" => {
                let Ok(exe) = std::env::current_exe() else {
                    std::process::exit(3);
                };
                let Ok(status) = std::process::Command::new(exe)
                    .arg("--exact")
                    .arg("ipc::tests::ipc_client_helper_anchor")
                    .env(HELPER_MODE_ENV, "managed_connect")
                    .env(HELPER_ENDPOINT_ENV, &ep_raw)
                    .status()
                else {
                    std::process::exit(4);
                };
                std::process::exit(status.code().unwrap_or(5));
            }
            _ => std::process::exit(6),
        }
    }

    #[test]
    fn derives_short_unix_socket_for_deep_data_dir_and_exchanges_bytes() {
        let id = crate::random::generate_host_boot_id().unwrap_or(1);
        let deep_base = std::env::temp_dir()
            .join(format!("auriga-deep-ipc-{}-{id:x}", std::process::id()))
            .join("segment_alpha_1234567890")
            .join("segment_beta_1234567890")
            .join("segment_gamma_1234567890")
            .join("segment_delta_1234567890");
        assert!(deep_base.to_string_lossy().len() > 120);

        let Ok(endpoint) = LocalOwnerEndpoint::for_data_dir(&deep_base) else {
            unreachable!("深层路径必须派生合法短路径端点");
        };

        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;

            let sock_bytes = endpoint.unix_socket_path().as_os_str().as_bytes().len();
            assert!(
                sock_bytes < 104,
                "Unix 套接字路径字节数 ({sock_bytes}) 必须严格小于 104"
            );
        }

        let registry = ManagedProcessRegistry::new();
        let Ok(mut listener) = LocalOwnerListener::bind(endpoint.clone(), registry) else {
            unreachable!("绑定本机 Owner 通道失败");
        };

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let dir_mode = fs::metadata(endpoint.unix_parent_dir())
                .map(|m| m.permissions().mode() & 0o777)
                .ok();
            let sock_mode = fs::metadata(endpoint.unix_socket_path())
                .map(|m| m.permissions().mode() & 0o777)
                .ok();
            assert_eq!(dir_mode, Some(0o700));
            assert_eq!(sock_mode, Some(0o600));
        }

        let ep_display = endpoint.as_display_path();
        let Ok(exe) = std::env::current_exe() else {
            unreachable!("无法获取当前测试二进制路径");
        };

        let server_handle = std::thread::spawn(move || {
            let Ok((mut stream, identity)) = listener.accept() else {
                return Err("accept 失败".to_owned());
            };
            let mut req = [0_u8; 4];
            if stream.read_exact(&mut req).is_err() || &req != b"PING" {
                return Err("未收到 PING".to_owned());
            }
            if stream.write_all(b"PONG").is_err() || stream.flush().is_err() {
                return Err("写回 PONG 失败".to_owned());
            }
            Ok(identity)
        });

        let Ok(client_status) = std::process::Command::new(exe)
            .arg("--exact")
            .arg("ipc::tests::ipc_client_helper_anchor")
            .env(HELPER_MODE_ENV, "ping")
            .env(HELPER_ENDPOINT_ENV, ep_display)
            .status()
        else {
            unreachable!("拉起同用户非受管客户端失败");
        };

        let server_res = server_handle
            .join()
            .unwrap_or_else(|_| Err("服务端线程异常".to_owned()));
        assert!(
            server_res.is_ok(),
            "服务端应完成对端校验与读写：{server_res:?}"
        );
        assert_eq!(client_status.code(), Some(0));
    }

    #[test]
    #[cfg(unix)]
    fn managed_peer_blocks_until_group_publication() {
        use crate::process::AdmissionTest;
        use std::sync::{Mutex, mpsc};
        let registry = ManagedProcessRegistry::new();
        let endpoint = LocalOwnerEndpoint::from_tag(&unique_tag("publish")).unwrap();
        let mut listener = LocalOwnerListener::bind(endpoint.clone(), registry.clone()).unwrap();
        let (checking, entered) = mpsc::channel();
        let (release, gate) = mpsc::channel();
        registry
            .admission_test
            .set(AdmissionTest {
                checking,
                release: Mutex::new(gate),
            })
            .unwrap();
        let mut spec = ManagedProcessSpec::new(std::env::current_exe().unwrap());
        spec.args = vec![
            "--exact".into(),
            "ipc::tests::ipc_client_helper_anchor".into(),
        ];
        spec.env_overrides
            .insert(HELPER_MODE_ENV.into(), "managed_connect".into());
        spec.env_overrides
            .insert(HELPER_ENDPOINT_ENV.into(), endpoint.as_display_path());
        // Linux 的父线程退出信号绑定创建线程，必须让该线程存活到辅助进程退出。
        let child = std::thread::spawn(move || {
            let mut group = registry.spawn(&spec).unwrap();
            group.wait_timeout(Duration::from_secs(3)).unwrap()
        });
        let (result, received) = mpsc::channel();
        let accept = std::thread::spawn(move || {
            let _ = result.send(matches!(
                listener.accept(),
                Err(PlatformError::PeerRejected { .. })
            ));
        });
        entered.recv_timeout(Duration::from_secs(3)).unwrap();
        assert!(matches!(
            received.recv_timeout(Duration::from_millis(100)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ));
        release.send(()).unwrap();
        assert!(received.recv_timeout(Duration::from_secs(3)).unwrap());
        accept.join().unwrap();
        assert_eq!(child.join().unwrap(), Some(0));
    }
    #[test]
    fn rejects_cross_user_and_managed_process_tree_connections() {
        let registry = ManagedProcessRegistry::new();
        let Ok(owner) = current_os_user_id() else {
            unreachable!("无法读取当前操作系统用户");
        };
        assert!(matches!(
            verify_peer_identity(
                &LocalPeerIdentity {
                    os_user_id: format!("{owner}-other"),
                    pid: std::process::id(),
                },
                &owner,
                &registry,
            ),
            Err(PlatformError::PeerRejected { .. })
        ));
        assert!(matches!(
            verify_peer_identity(
                &LocalPeerIdentity {
                    os_user_id: owner.clone(),
                    pid: 0,
                },
                &owner,
                &registry,
            ),
            Err(PlatformError::PeerRejected { .. })
        ));

        let Ok(endpoint) = LocalOwnerEndpoint::from_tag(&unique_tag("sec")) else {
            unreachable!("创建隔离测试端点失败");
        };
        let Ok(mut listener) = LocalOwnerListener::bind(endpoint.clone(), Arc::clone(&registry))
        else {
            unreachable!("绑定测试监听器失败");
        };
        let ep_display = endpoint.as_display_path();
        let Ok(exe) = std::env::current_exe() else {
            unreachable!("无法获取测试可执行路径");
        };

        // 验证 1：直接受管子进程连入被拒；验证 2：受管孙进程连入同样被拒。
        for mode in ["managed_connect", "managed_grandchild_connect"] {
            let mut spec = ManagedProcessSpec::new(&exe);
            spec.args = vec![
                OsString::from("--exact"),
                OsString::from("ipc::tests::ipc_client_helper_anchor"),
            ];
            spec.stdin = ProcessStdio::Null;
            spec.stdout = ProcessStdio::Null;
            spec.stderr = ProcessStdio::Null;
            spec.env_overrides
                .insert(HELPER_MODE_ENV.to_owned(), mode.to_owned());
            spec.env_overrides
                .insert(HELPER_ENDPOINT_ENV.to_owned(), ep_display.clone());

            let Ok(mut managed_group) = registry.spawn(&spec) else {
                unreachable!("拉起受管测试进程失败");
            };

            let accept_res = listener.accept();
            assert!(
                matches!(accept_res, Err(PlatformError::PeerRejected { .. })),
                "模式 {mode} 必须触发 PeerRejected，实际：{accept_res:?}"
            );

            let child_exit = managed_group.wait_timeout(Duration::from_secs(5));
            assert!(
                matches!(child_exit, Ok(Some(0))),
                "对端必须被拒绝关闭：{child_exit:?}"
            );
            let _ = managed_group.terminate_and_wait(Duration::from_secs(2));
        }

        // 验证 3：非受管同用户正常连接仍可获准收发。
        let server_thread = std::thread::spawn(move || {
            let Ok((mut stream, _)) = listener.accept() else {
                return false;
            };
            let mut req = [0_u8; 4];
            stream.read_exact(&mut req).is_ok()
                && &req == b"PING"
                && stream.write_all(b"PONG").is_ok()
        });
        let Ok(normal_status) = std::process::Command::new(&exe)
            .arg("--exact")
            .arg("ipc::tests::ipc_client_helper_anchor")
            .env(HELPER_MODE_ENV, "ping")
            .env(HELPER_ENDPOINT_ENV, ep_display)
            .status()
        else {
            unreachable!("拉起正常客户端失败");
        };
        assert_eq!(normal_status.code(), Some(0));
        assert_eq!(server_thread.join().ok(), Some(true));
    }

    #[cfg(unix)]
    #[test]
    fn small_socket_buffer_allows_full_blob_transfer_before_deadline()
    -> Result<(), Box<dyn std::error::Error>> {
        use std::os::fd::AsRawFd;
        use std::os::unix::net::UnixStream;

        let (stream, peer) = UnixStream::pair()?;
        let capacity: libc::c_int = 4096;
        // SAFETY: stream 持有描述符，参数指向有效的整数且长度与类型一致。
        let rc = unsafe {
            libc::setsockopt(
                stream.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_SNDBUF,
                (&raw const capacity).cast(),
                libc::socklen_t::try_from(std::mem::size_of_val(&capacity))?,
            )
        };
        if rc != 0 {
            return Err(io::Error::last_os_error().into());
        }
        let mut writer = LocalOwnerStream { stream };
        let mut reader = LocalOwnerStream { stream: peer };
        let stop = AtomicBool::new(false);
        for len in [2 * 1024 * 1024, 16 * 1024 * 1024] {
            let payload = vec![0x42; len];
            let mut received = vec![0; len];
            let timeout = Duration::from_secs(5);
            std::thread::scope(|scope| -> io::Result<()> {
                let task = scope
                    .spawn(|| read_exact_with_timeout(&mut reader, &mut received, timeout, &stop));
                writer.write_until(&payload, Instant::now() + timeout, &stop)?;
                task.join()
                    .map_err(|_| io::Error::other("reader panicked"))?
            })?;
            assert_eq!(
                received.iter().zip(&payload).position(|(a, b)| a != b),
                None
            );
        }
        Ok(())
    }

    #[test]
    fn bounded_writes_stop_when_either_peer_refuses_to_read()
    -> Result<(), Box<dyn std::error::Error>> {
        for server_writes in [false, true] {
            for cancel in [false, true] {
                let endpoint = LocalOwnerEndpoint::from_tag(&unique_tag("limit"))?;
                let mut listener =
                    LocalOwnerListener::bind(endpoint.clone(), ManagedProcessRegistry::new())?;
                let client = std::thread::spawn(move || LocalOwnerStream::connect(&endpoint));
                let (mut server, _) = listener.accept()?;
                let mut client = client.join().map_err(|_| "client panicked")??;
                let writer = if server_writes {
                    &mut server
                } else {
                    &mut client
                };
                let stop = AtomicBool::new(false);
                let payload = vec![0x42; 16 * 1024 * 1024];
                let started = Instant::now();
                let result = std::thread::scope(|scope| {
                    if cancel {
                        scope.spawn(|| {
                            std::thread::sleep(Duration::from_millis(50));
                            stop.store(true, Ordering::Release);
                        });
                    }
                    let deadline = started
                        + if cancel {
                            Duration::from_secs(5)
                        } else {
                            Duration::from_millis(150)
                        };
                    writer.write_until(&payload, deadline, &stop)
                });
                assert_eq!(
                    result.err().map(|e| e.kind()),
                    Some(if cancel {
                        io::ErrorKind::Interrupted
                    } else {
                        io::ErrorKind::TimedOut
                    })
                );
                assert!(started.elapsed() < Duration::from_secs(3));
            }
        }
        Ok(())
    }

    #[test]
    fn timeout_read_does_not_block_writes_and_listener_wakes_for_shutdown() {
        let registry = ManagedProcessRegistry::new();
        let Ok(endpoint) = LocalOwnerEndpoint::from_tag(&unique_tag("wake")) else {
            unreachable!("创建唤醒测试端点失败");
        };
        let Ok(mut listener) = LocalOwnerListener::bind(endpoint.clone(), Arc::clone(&registry))
        else {
            unreachable!("绑定测试监听器失败");
        };

        // 1. 验证静默对端触发 read_with_timeout 返回 Ok(None) 且随后写通道不阻塞、读数据与 EOF 正常。
        let ep_client = endpoint.clone();
        let client_handle = std::thread::spawn(move || {
            let Ok(mut client) = LocalOwnerStream::connect(&ep_client) else {
                return Err("客户端连接失败".to_owned());
            };
            // 先保持静默让服务端超时，再读取服务端下发的帧。
            let mut down = [0_u8; 4];
            if client.read_exact(&mut down).is_err() || &down != b"DOWN" {
                return Err("客户端未能收到下行 DOWN 帧".to_owned());
            }
            if client.write_all(b"UP").is_err() || client.flush().is_err() {
                return Err("客户端发送 UP 失败".to_owned());
            }
            drop(client);
            Ok(())
        });

        let stop = Arc::new(AtomicBool::new(false));
        let Ok(Some((mut server_stream, _))) = listener.accept_interruptible(&stop) else {
            unreachable!("必须正常受理客户端连接");
        };

        let mut buf = [0_u8; 16];
        let start = Instant::now();
        let timed_out = server_stream.read_with_timeout(&mut buf, Duration::from_millis(50));
        let elapsed = start.elapsed();
        assert!(
            matches!(timed_out, Ok(None)),
            "静默期间 read_with_timeout 必须返回 Ok(None)，实际：{timed_out:?}"
        );
        assert!(
            elapsed >= Duration::from_millis(35) && elapsed < Duration::from_millis(500),
            "超时窗口超出合理范围：{elapsed:?}"
        );

        assert!(server_stream.write_all(b"DOWN").is_ok());
        assert!(server_stream.flush().is_ok());

        let got = server_stream.read_with_timeout(&mut buf, Duration::from_secs(2));
        assert!(matches!(got, Ok(Some(2))), "应读到 UP 字节：{got:?}");
        assert_eq!(&buf[..2], b"UP");

        let eof = server_stream.read_with_timeout(&mut buf, Duration::from_secs(2));
        assert!(matches!(eof, Ok(Some(0))), "对端断开应返回 EOF：{eof:?}");
        assert_eq!(client_handle.join().ok(), Some(Ok(())));

        // 2. 验证 accept_interruptible 在阻塞等待时可被 wake_for_shutdown 在 <500ms 内干净退出。
        let stop_bg = Arc::clone(&stop);
        let bg = std::thread::spawn(move || listener.accept_interruptible(&stop_bg));
        std::thread::sleep(Duration::from_millis(60));
        let wake_start = Instant::now();
        LocalOwnerListener::wake_for_shutdown(&endpoint, &stop);
        let bg_res = bg.join().unwrap_or_else(|_| unreachable!("监听线程 panic"));
        let wake_elapsed = wake_start.elapsed();
        assert!(
            matches!(bg_res, Ok(None)),
            "停机唤醒后 accept_interruptible 必须返回 Ok(None)，实际：{bg_res:?}"
        );
        assert!(
            wake_elapsed < Duration::from_millis(500),
            "停机唤醒退出耗时过长：{wake_elapsed:?}"
        );
    }

    #[test]
    fn resolves_live_peer_executable_path_and_rejects_dead_or_invalid_pids() {
        // 无效 PID 必须明确报错而非 panic 或返回空路径。
        assert!(resolve_peer_executable_path(0).is_err());
        assert!(resolve_peer_executable_path(u32::MAX - 1).is_err());

        let registry = ManagedProcessRegistry::new();
        let Ok(endpoint) = LocalOwnerEndpoint::from_tag(&unique_tag("exe")) else {
            unreachable!("创建隔离测试端点失败");
        };
        let Ok(mut listener) = LocalOwnerListener::bind(endpoint.clone(), registry) else {
            unreachable!("绑定测试监听器失败");
        };
        let ep_display = endpoint.as_display_path();
        let Ok(exe) = std::env::current_exe() else {
            unreachable!("无法获取当前测试二进制路径");
        };
        let Ok(expected_canonical) = canonicalize_workspace_path(&exe) else {
            unreachable!("当前测试二进制路径必须可规范化");
        };

        let server_thread = std::thread::spawn(move || {
            let Ok((mut stream, peer)) = listener.accept() else {
                return Err("accept 失败".to_owned());
            };
            let resolved = resolve_peer_executable_path(peer.pid)
                .map_err(|err| format!("查询存活对端路径失败：{err}"))?;
            let mut req = [0_u8; 4];
            if stream.read_exact(&mut req).is_err() || &req != b"PING" {
                return Err("未收到 PING".to_owned());
            }
            if stream.write_all(b"PONG").is_err() || stream.flush().is_err() {
                return Err("写回 PONG 失败".to_owned());
            }
            Ok((peer.pid, resolved))
        });

        let Ok(mut child) = std::process::Command::new(&exe)
            .arg("--exact")
            .arg("ipc::tests::ipc_client_helper_anchor")
            .env(HELPER_MODE_ENV, "ping")
            .env(HELPER_ENDPOINT_ENV, ep_display)
            .spawn()
        else {
            unreachable!("拉起非受管子进程失败");
        };
        let child_status = child
            .wait()
            .unwrap_or_else(|_| unreachable!("等待子进程失败"));
        assert_eq!(child_status.code(), Some(0));

        let Ok((peer_pid, resolved_path)) = server_thread
            .join()
            .unwrap_or_else(|_| Err("服务端线程异常".to_owned()))
        else {
            unreachable!("服务端对端路径查询必须成功");
        };
        assert_eq!(resolved_path, expected_canonical);

        // 对端进程退出并被回收后，再次查询同 PID 必须返回错误。
        let dead_res = resolve_peer_executable_path(peer_pid);
        assert!(
            dead_res.is_err(),
            "已退出回收的 PID {peer_pid} 不应再返回有效路径：{dead_res:?}"
        );
    }

    #[test]
    fn local_owner_stream_has_pending_read_or_eof_tracks_data_and_close() {
        let registry = ManagedProcessRegistry::new();
        let Ok(endpoint) = LocalOwnerEndpoint::from_tag(&unique_tag("peek")) else {
            unreachable!("创建隔离测试端点失败");
        };
        let Ok(mut listener) = LocalOwnerListener::bind(endpoint.clone(), registry) else {
            unreachable!("绑定测试监听器失败");
        };

        let server_thread = std::thread::spawn(move || {
            let Ok((mut server, _)) = listener.accept() else {
                return Err("accept 失败".to_owned());
            };
            // 等待客户端发来同步信号后再写入 1 字节，验证从 false 跃迁到 true。
            let mut sync = [0_u8; 1];
            server
                .read_exact(&mut sync)
                .map_err(|err| format!("读取第一阶段同步字节失败：{err}"))?;
            server
                .write_all(b"A")
                .and_then(|()| server.flush())
                .map_err(|err| format!("写入测试字节失败：{err}"))?;
            // 等待第二阶段同步信号后关闭连接，验证 EOF 时返回 true。
            server
                .read_exact(&mut sync)
                .map_err(|err| format!("读取第二阶段同步字节失败：{err}"))?;
            drop(server);
            Ok(())
        });

        let Ok(mut client) = LocalOwnerStream::connect(&endpoint) else {
            unreachable!("连接测试端点失败");
        };
        assert!(
            !client
                .has_pending_read_or_eof()
                .unwrap_or_else(|_| unreachable!("空闲探测不应失败"))
        );

        assert!(client.write_all(b"1").and_then(|()| client.flush()).is_ok());
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while !client
            .has_pending_read_or_eof()
            .unwrap_or_else(|_| unreachable!("探测可读字节失败"))
        {
            assert!(std::time::Instant::now() < deadline, "等待可读字节探测超时");
            std::thread::sleep(Duration::from_millis(5));
        }

        let mut recv = [0_u8; 1];
        assert!(client.read_exact(&mut recv).is_ok());
        assert_eq!(&recv, b"A");
        assert!(
            !client
                .has_pending_read_or_eof()
                .unwrap_or_else(|_| unreachable!("读空后探测不应失败"))
        );

        assert!(client.write_all(b"2").and_then(|()| client.flush()).is_ok());
        let eof_deadline = std::time::Instant::now() + Duration::from_secs(2);
        while !client
            .has_pending_read_or_eof()
            .unwrap_or_else(|_| unreachable!("探测 EOF 不应失败"))
        {
            assert!(
                std::time::Instant::now() < eof_deadline,
                "等待对端关闭 EOF 探测超时"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            client
                .read_with_timeout(&mut recv, Duration::from_millis(200))
                .unwrap_or_else(|_| unreachable!("EOF 读取不应失败")),
            Some(0)
        );
        assert!(
            server_thread
                .join()
                .unwrap_or_else(|_| Err("服务端线程异常".to_owned()))
                .is_ok()
        );
    }
}
