//! 三平台（Windows / macOS / Linux）零新增外部依赖的纯同步网络接口与路由变动只读监听器。
//!
//! # 设计与安全边界
//! - 严格同步阻塞原语，零 `tokio` / `tracing` / `rusqlite` 依赖；
//! - Windows 使用 `NotifyIpInterfaceChange` + `NotifyRouteChange2`，系统回调仅置位原子/短锁脏标记并唤醒防抖线程，
//!   绝不在系统回调内重入 `CancelMibChangeNotify2`；半初始化失败先撤销首个句柄再释放上下文；
//!   关闭严格遵循“先 `CancelMibChangeNotify2` 排空在途回调 → 停止并 `join` 防抖线程 → 释放上下文”防 UAF 顺序；
//! - Linux 使用 `AF_NETLINK`（`NETLINK_ROUTE`）+ `pipe2(..., O_NONBLOCK | O_CLOEXEC)` + `poll`；
//! - macOS 使用 `PF_ROUTE` + `pipe` + `fcntl(FD_CLOEXEC/O_NONBLOCK)` + `poll`；
//! - 受限环境初始化失败时返回结构化 [`PlatformError`]，供上层记脱敏告警并静默降级。

use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::error::PlatformError;

/// 网络接口或路由变动通知接收端。
pub trait NetworkChangeSink: Send + Sync + 'static {
    /// 在完成防抖合并后触发，通知上层快速探活远程连接。
    fn on_network_changed(&self);
}

#[derive(Debug, Default)]
struct DebounceFlags {
    dirty: bool,
    last_pulse: Option<Instant>,
    stop: bool,
}

#[derive(Debug)]
struct DebounceSignal {
    flags: Mutex<DebounceFlags>,
    cv: Condvar,
}

impl DebounceSignal {
    fn new() -> Self {
        Self {
            flags: Mutex::new(DebounceFlags::default()),
            cv: Condvar::new(),
        }
    }

    fn mark_dirty(&self) {
        let mut guard = self
            .flags
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.dirty = true;
        guard.last_pulse = Some(Instant::now());
        self.cv.notify_all();
    }

    fn request_stop(&self) {
        let mut guard = self
            .flags
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.stop = true;
        self.cv.notify_all();
    }
}

fn spawn_debounce_thread(
    signal: Arc<DebounceSignal>,
    debounce: Duration,
    sink: Arc<dyn NetworkChangeSink>,
) -> Result<JoinHandle<()>, PlatformError> {
    thread::Builder::new()
        .name("auriga-net-debounce".to_owned())
        .spawn(move || run_debounce_loop(&signal, debounce, &*sink))
        .map_err(|err| PlatformError::io("启动网络变动防抖线程", err))
}

fn run_debounce_loop(signal: &DebounceSignal, debounce: Duration, sink: &dyn NetworkChangeSink) {
    let mut guard = signal
        .flags
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);

    loop {
        while !guard.dirty && !guard.stop {
            guard = signal
                .cv
                .wait(guard)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        if guard.stop {
            return;
        }

        loop {
            if guard.stop {
                return;
            }
            let now = Instant::now();
            let last = guard.last_pulse.unwrap_or(now);
            let deadline = last + debounce;
            if now >= deadline {
                guard.dirty = false;
                guard.last_pulse = None;
                break;
            }
            let wait_for = deadline.saturating_duration_since(now);
            let (next_guard, _) = signal
                .cv
                .wait_timeout(guard, wait_for)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            guard = next_guard;
        }

        drop(guard);
        sink.on_network_changed();
        guard = signal
            .flags
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
    }
}

trait WatcherBackend: Send {
    fn shutdown(&mut self);
}

/// 测试用可控网络脉冲注入句柄。
#[derive(Clone)]
pub struct TestNetworkPulseHandle {
    signal: Arc<DebounceSignal>,
}

impl TestNetworkPulseHandle {
    /// 模拟注入一次底层网络接口/路由变动信号。
    pub fn trigger(&self) {
        self.signal.mark_dirty();
    }
}

struct TestBackend {
    stopped: Arc<std::sync::atomic::AtomicBool>,
}

impl WatcherBackend for TestBackend {
    fn shutdown(&mut self) {
        self.stopped
            .store(true, std::sync::atomic::Ordering::Release);
    }
}

/// 跨平台纯同步网络接口与路由变动监听器句柄。
pub struct NetworkChangeWatcher {
    backend: Option<Box<dyn WatcherBackend>>,
    signal: Arc<DebounceSignal>,
    debounce_thread: Option<JoinHandle<()>>,
}

impl NetworkChangeWatcher {
    /// 启动当前平台网络接口与路由变动监听，并按 `debounce` 合并突发脉冲后回调 `sink`。
    ///
    /// # Errors
    ///
    /// 若系统权限/受限容器拒绝创建监听句柄或启动防抖线程失败，返回结构化 [`PlatformError`]。
    pub fn start(
        debounce: Duration,
        sink: Arc<dyn NetworkChangeSink>,
    ) -> Result<Self, PlatformError> {
        let signal = Arc::new(DebounceSignal::new());
        let backend = start_platform_backend(Arc::clone(&signal))?;
        let debounce_thread = match spawn_debounce_thread(Arc::clone(&signal), debounce, sink) {
            Ok(handle) => handle,
            Err(err) => {
                let mut backend = backend;
                backend.shutdown();
                return Err(err);
            }
        };
        Ok(Self {
            backend: Some(backend),
            signal,
            debounce_thread: Some(debounce_thread),
        })
    }

    /// 使用可控测试替身启动监听（支持注入模拟失败以验证降级路径，或注入可控脉冲验证防抖）。
    ///
    /// # Errors
    ///
    /// 当 `simulated_error` 为 `Some` 时返回对应 [`PlatformError`]。
    pub fn start_with_backend_for_test(
        debounce: Duration,
        sink: Arc<dyn NetworkChangeSink>,
        simulated_error: Option<PlatformError>,
    ) -> Result<(Self, TestNetworkPulseHandle), PlatformError> {
        if let Some(err) = simulated_error {
            return Err(err);
        }
        let signal = Arc::new(DebounceSignal::new());
        let pulse = TestNetworkPulseHandle {
            signal: Arc::clone(&signal),
        };
        let stopped = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let backend: Box<dyn WatcherBackend> = Box::new(TestBackend { stopped });
        let debounce_thread = spawn_debounce_thread(Arc::clone(&signal), debounce, sink)?;
        Ok((
            Self {
                backend: Some(backend),
                signal,
                debounce_thread: Some(debounce_thread),
            },
            pulse,
        ))
    }

    /// 幂等同步停机：先注销系统句柄等待全部在途回调退出，再停止防抖线程并释放上下文。
    pub fn shutdown(mut self) {
        self.shutdown_inner();
    }

    fn shutdown_inner(&mut self) {
        if let Some(mut backend) = self.backend.take() {
            backend.shutdown();
        }
        self.signal.request_stop();
        if let Some(handle) = self.debounce_thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for NetworkChangeWatcher {
    fn drop(&mut self) {
        self.shutdown_inner();
    }
}

#[cfg(windows)]
fn start_platform_backend(
    signal: Arc<DebounceSignal>,
) -> Result<Box<dyn WatcherBackend>, PlatformError> {
    windows_impl::start_windows_backend(signal).map(|b| Box::new(b) as Box<dyn WatcherBackend>)
}

#[cfg(unix)]
fn start_platform_backend(
    signal: Arc<DebounceSignal>,
) -> Result<Box<dyn WatcherBackend>, PlatformError> {
    unix_impl::start_unix_backend(signal).map(|b| Box::new(b) as Box<dyn WatcherBackend>)
}

#[cfg(windows)]
mod windows_impl {
    use std::ffi::c_void;
    use std::io;
    use std::ptr;
    use std::sync::Arc;

    use windows_sys::Win32::Foundation::{HANDLE, NO_ERROR, WIN32_ERROR};
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        CancelMibChangeNotify2, MIB_IPFORWARD_ROW2, MIB_IPINTERFACE_ROW, MIB_NOTIFICATION_TYPE,
        NotifyIpInterfaceChange, NotifyRouteChange2,
    };
    use windows_sys::Win32::Networking::WinSock::AF_UNSPEC;

    use super::{DebounceSignal, WatcherBackend};
    use crate::error::PlatformError;

    pub(super) struct CallbackContext {
        signal: Arc<DebounceSignal>,
    }

    unsafe extern "system" fn on_ip_interface_change(
        callercontext: *const c_void,
        _row: *const MIB_IPINTERFACE_ROW,
        _notificationtype: MIB_NOTIFICATION_TYPE,
    ) {
        if callercontext.is_null() {
            return;
        }
        // SAFETY: `callercontext` 在整个系统注册存活期内始终指向有效 `CallbackContext`，
        // 且 `shutdown()` 会先调用 `CancelMibChangeNotify2` 阻塞排空所有在途回调后才释放该堆分配。
        let ctx = unsafe { &*callercontext.cast::<CallbackContext>() };
        ctx.signal.mark_dirty();
    }

    unsafe extern "system" fn on_route_change(
        callercontext: *const c_void,
        _row: *const MIB_IPFORWARD_ROW2,
        _notificationtype: MIB_NOTIFICATION_TYPE,
    ) {
        if callercontext.is_null() {
            return;
        }
        // SAFETY: 同 `on_ip_interface_change`，由 `CancelMibChangeNotify2` 保证回调结束前上下文不释放。
        let ctx = unsafe { &*callercontext.cast::<CallbackContext>() };
        ctx.signal.mark_dirty();
    }

    pub(super) struct WindowsBackend {
        iface_handle: Option<HANDLE>,
        route_handle: Option<HANDLE>,
        ctx_ptr: *mut CallbackContext,
    }

    // SAFETY: `HANDLE` 仅在创建与 `CancelMibChangeNotify2` 注销间转移所有权，Windows IpHelper 句柄线程安全可注销；
    // `ctx_ptr` 指向只读共享的 `CallbackContext(Arc<DebounceSignal>)` 且仅在注销完成后由唯一所有者释放。
    unsafe impl Send for WindowsBackend {}

    impl WatcherBackend for WindowsBackend {
        fn shutdown(&mut self) {
            if let Some(handle) = self.iface_handle.take() {
                // SAFETY: `handle` 为 `NotifyIpInterfaceChange` 成功返回的非空通知句柄，
                // 调用 `CancelMibChangeNotify2` 会阻塞直到所有在途接口回调执行完毕。
                unsafe {
                    let _ = CancelMibChangeNotify2(handle);
                }
            }
            if let Some(handle) = self.route_handle.take() {
                // SAFETY: `handle` 为 `NotifyRouteChange2` 成功返回的非空通知句柄，
                // 调用 `CancelMibChangeNotify2` 会阻塞直到所有在途路由回调执行完毕。
                unsafe {
                    let _ = CancelMibChangeNotify2(handle);
                }
            }
            if !self.ctx_ptr.is_null() {
                let raw = std::mem::replace(&mut self.ctx_ptr, ptr::null_mut());
                // SAFETY: 上述两个系统通知句柄均已完成 `CancelMibChangeNotify2`，不存在任何在途回调访问 `raw`。
                unsafe {
                    drop(Box::from_raw(raw));
                }
            }
        }
    }

    impl Drop for WindowsBackend {
        fn drop(&mut self) {
            self.shutdown();
        }
    }

    pub(super) fn start_windows_backend(
        signal: Arc<DebounceSignal>,
    ) -> Result<WindowsBackend, PlatformError> {
        start_windows_backend_with_ops(
            signal,
            |ctx_ptr, handle| {
                // SAFETY: `ctx_ptr` 指向堆分配的有效上下文且在注销前不会释放，`handle` 为有效可写输出指针。
                unsafe {
                    NotifyIpInterfaceChange(
                        AF_UNSPEC,
                        Some(on_ip_interface_change),
                        ctx_ptr.cast::<c_void>(),
                        false,
                        handle,
                    )
                }
            },
            |ctx_ptr, handle| {
                // SAFETY: 同上。
                unsafe {
                    NotifyRouteChange2(
                        AF_UNSPEC,
                        Some(on_route_change),
                        ctx_ptr.cast::<c_void>(),
                        false,
                        handle,
                    )
                }
            },
            |handle| {
                // SAFETY: `handle` 来自成功注册返回的通知句柄。
                unsafe { CancelMibChangeNotify2(handle) }
            },
        )
    }

    pub(super) fn start_windows_backend_with_ops<FIface, FRoute, FCancel>(
        signal: Arc<DebounceSignal>,
        register_iface: FIface,
        register_route: FRoute,
        cancel_handle: FCancel,
    ) -> Result<WindowsBackend, PlatformError>
    where
        FIface: FnOnce(*const CallbackContext, *mut HANDLE) -> WIN32_ERROR,
        FRoute: FnOnce(*const CallbackContext, *mut HANDLE) -> WIN32_ERROR,
        FCancel: Fn(HANDLE) -> WIN32_ERROR,
    {
        let ctx_ptr = Box::into_raw(Box::new(CallbackContext { signal }));

        let mut iface_handle: HANDLE = ptr::null_mut();
        let rc_iface = register_iface(ctx_ptr, &raw mut iface_handle);
        if rc_iface != NO_ERROR || iface_handle.is_null() {
            // SAFETY: 注册失败且无有效通知句柄，`ctx_ptr` 未被任何回调持有，直接回收。
            unsafe {
                drop(Box::from_raw(ctx_ptr));
            }
            return Err(PlatformError::io(
                "注册 Windows IP 接口变动监听",
                io::Error::from_raw_os_error(i32::try_from(rc_iface).unwrap_or(i32::MAX)),
            ));
        }

        let mut route_handle: HANDLE = ptr::null_mut();
        let rc_route = register_route(ctx_ptr, &raw mut route_handle);
        if rc_route != NO_ERROR || route_handle.is_null() {
            // 半初始化回滚：必须先撤销首个已注册句柄并等待其在途回调彻底结束，再释放 `ctx_ptr`。
            let _ = cancel_handle(iface_handle);
            // SAFETY: 首个句柄已注销完成，第二个句柄注册失败，`ctx_ptr` 无任何外部引用。
            unsafe {
                drop(Box::from_raw(ctx_ptr));
            }
            return Err(PlatformError::io(
                "注册 Windows 路由变动监听",
                io::Error::from_raw_os_error(i32::try_from(rc_route).unwrap_or(i32::MAX)),
            ));
        }

        Ok(WindowsBackend {
            iface_handle: Some(iface_handle),
            route_handle: Some(route_handle),
            ctx_ptr,
        })
    }
}

#[cfg(unix)]
mod unix_impl {
    use std::io;
    use std::os::fd::RawFd;
    use std::sync::Arc;
    use std::thread::{self, JoinHandle};

    use super::{DebounceSignal, WatcherBackend};
    use crate::error::PlatformError;

    struct OwnedFd(RawFd);

    impl OwnedFd {
        fn raw(&self) -> RawFd {
            self.0
        }
    }

    impl Drop for OwnedFd {
        fn drop(&mut self) {
            if self.0 >= 0 {
                // SAFETY: `self.0` 为本结构独占持有的有效文件描述符且仅在 `Drop` 关闭一次。
                unsafe {
                    let _ = libc::close(self.0);
                }
                self.0 = -1;
            }
        }
    }

    pub(super) struct UnixBackend {
        wake_write: Option<OwnedFd>,
        reader_thread: Option<JoinHandle<()>>,
    }

    impl WatcherBackend for UnixBackend {
        fn shutdown(&mut self) {
            if let Some(write_fd) = self.wake_write.take() {
                let byte: u8 = 1;
                // SAFETY: `write_fd` 为已打开的管道写端，`byte` 为有效的 1 字节栈缓冲。
                unsafe {
                    let _ =
                        libc::write(write_fd.raw(), (&raw const byte).cast::<libc::c_void>(), 1);
                }
                drop(write_fd);
            }
            if let Some(handle) = self.reader_thread.take() {
                let _ = handle.join();
            }
        }
    }

    impl Drop for UnixBackend {
        fn drop(&mut self) {
            self.shutdown();
        }
    }

    #[cfg(target_os = "macos")]
    fn set_cloexec_and_nonblock(fd: RawFd, ctx: &'static str) -> Result<(), PlatformError> {
        // SAFETY: `fd` 为刚创建的合法文件描述符，调用标准 `fcntl` 设置 `FD_CLOEXEC` 与 `O_NONBLOCK`。
        unsafe {
            let descriptor_flags = libc::fcntl(fd, libc::F_GETFD);
            if descriptor_flags < 0
                || libc::fcntl(fd, libc::F_SETFD, descriptor_flags | libc::FD_CLOEXEC) < 0
            {
                return Err(PlatformError::io(ctx, io::Error::last_os_error()));
            }
            let status_flags = libc::fcntl(fd, libc::F_GETFL);
            if status_flags < 0
                || libc::fcntl(fd, libc::F_SETFL, status_flags | libc::O_NONBLOCK) < 0
            {
                return Err(PlatformError::io(ctx, io::Error::last_os_error()));
            }
        }
        Ok(())
    }

    #[cfg(target_os = "linux")]
    fn create_route_socket_and_pipe() -> Result<(OwnedFd, OwnedFd, OwnedFd), PlatformError> {
        // SAFETY: 使用标准 Linux `AF_NETLINK` + `SOCK_RAW | SOCK_NONBLOCK | SOCK_CLOEXEC` 打开只读路由监听套接字。
        let sock_raw = unsafe {
            libc::socket(
                libc::AF_NETLINK,
                libc::SOCK_RAW | libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC,
                libc::NETLINK_ROUTE,
            )
        };
        if sock_raw < 0 {
            return Err(PlatformError::io(
                "创建 Linux AF_NETLINK 路由套接字",
                io::Error::last_os_error(),
            ));
        }
        let sock = OwnedFd(sock_raw);

        // SAFETY: `sockaddr_nl` 为纯 C POD 结构，零初始化后写入协议族与多播组掩码。
        let mut addr: libc::sockaddr_nl = unsafe { std::mem::zeroed() };
        addr.nl_family = u16::try_from(libc::AF_NETLINK).unwrap_or(16);
        let groups = libc::RTMGRP_LINK
            | libc::RTMGRP_IPV4_IFADDR
            | libc::RTMGRP_IPV4_ROUTE
            | libc::RTMGRP_IPV6_IFADDR
            | libc::RTMGRP_IPV6_ROUTE;
        addr.nl_groups = u32::try_from(groups).unwrap_or(0);

        // SAFETY: `sock` 为合法 netlink 描述符，`addr` 地址与长度有效。
        let bind_rc = unsafe {
            libc::bind(
                sock.raw(),
                (&raw const addr).cast::<libc::sockaddr>(),
                u32::try_from(std::mem::size_of::<libc::sockaddr_nl>()).unwrap_or(12),
            )
        };
        if bind_rc < 0 {
            return Err(PlatformError::io(
                "绑定 Linux AF_NETLINK 路由组",
                io::Error::last_os_error(),
            ));
        }

        let mut pipe_fds = [-1_i32; 2];
        // SAFETY: `pipe_fds` 为有效可写 2 元素数组，直接传入 `pipe2(..., O_NONBLOCK | O_CLOEXEC)`。
        let pipe_rc =
            unsafe { libc::pipe2(pipe_fds.as_mut_ptr(), libc::O_NONBLOCK | libc::O_CLOEXEC) };
        if pipe_rc < 0 {
            return Err(PlatformError::io(
                "创建 Linux 停机唤醒管道",
                io::Error::last_os_error(),
            ));
        }
        Ok((sock, OwnedFd(pipe_fds[0]), OwnedFd(pipe_fds[1])))
    }

    #[cfg(target_os = "macos")]
    fn create_route_socket_and_pipe() -> Result<(OwnedFd, OwnedFd, OwnedFd), PlatformError> {
        // SAFETY: 使用标准 BSD `PF_ROUTE` 只读路由套接字，无需 root 权限。
        let sock_raw = unsafe { libc::socket(libc::PF_ROUTE, libc::SOCK_RAW, 0) };
        if sock_raw < 0 {
            return Err(PlatformError::io(
                "创建 macOS PF_ROUTE 路由套接字",
                io::Error::last_os_error(),
            ));
        }
        let sock = OwnedFd(sock_raw);
        set_cloexec_and_nonblock(sock.raw(), "配置 macOS PF_ROUTE 套接字非阻塞标志")?;

        let mut pipe_fds = [-1_i32; 2];
        // SAFETY: `pipe_fds` 为有效可写 2 元素数组。
        let pipe_rc = unsafe { libc::pipe(pipe_fds.as_mut_ptr()) };
        if pipe_rc < 0 {
            return Err(PlatformError::io(
                "创建 macOS 停机唤醒管道",
                io::Error::last_os_error(),
            ));
        }
        let read_fd = OwnedFd(pipe_fds[0]);
        let write_fd = OwnedFd(pipe_fds[1]);
        set_cloexec_and_nonblock(read_fd.raw(), "配置 macOS 管道读端标志")?;
        set_cloexec_and_nonblock(write_fd.raw(), "配置 macOS 管道写端标志")?;
        Ok((sock, read_fd, write_fd))
    }

    #[cfg(all(unix, not(any(target_os = "linux", target_os = "macos"))))]
    fn create_route_socket_and_pipe() -> Result<(OwnedFd, OwnedFd, OwnedFd), PlatformError> {
        Err(PlatformError::InvalidPath {
            context: "当前 Unix 平台暂不支持原生路由监听",
        })
    }

    pub(super) fn start_unix_backend(
        signal: Arc<DebounceSignal>,
    ) -> Result<UnixBackend, PlatformError> {
        let (sock_fd, wake_read_fd, wake_write_fd) = create_route_socket_and_pipe()?;
        let reader_thread = thread::Builder::new()
            .name("auriga-net-route-reader".to_owned())
            .spawn(move || run_unix_poll_loop(&sock_fd, &wake_read_fd, &signal))
            .map_err(|err| PlatformError::io("启动 Unix 网络路由监听线程", err))?;

        Ok(UnixBackend {
            wake_write: Some(wake_write_fd),
            reader_thread: Some(reader_thread),
        })
    }

    fn run_unix_poll_loop(sock_fd: &OwnedFd, wake_read_fd: &OwnedFd, signal: &DebounceSignal) {
        let mut buf = [0_u8; 4096];
        loop {
            let mut fds = [
                libc::pollfd {
                    fd: sock_fd.raw(),
                    events: libc::POLLIN,
                    revents: 0,
                },
                libc::pollfd {
                    fd: wake_read_fd.raw(),
                    events: libc::POLLIN,
                    revents: 0,
                },
            ];
            // SAFETY: `fds` 为 2 项有效栈上 `pollfd` 数组，`nfds = 2`，阻塞等待唤醒或路由报文。
            let rc = unsafe { libc::poll(fds.as_mut_ptr(), 2, -1) };
            if rc < 0 {
                let err = io::Error::last_os_error();
                if err.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return;
            }
            if (fds[1].revents & (libc::POLLIN | libc::POLLHUP | libc::POLLERR | libc::POLLNVAL))
                != 0
            {
                return;
            }
            if (fds[0].revents & libc::POLLIN) != 0 {
                let mut saw_message = false;
                loop {
                    // SAFETY: `sock_fd` 为非阻塞套接字，`buf` 为有效可写栈缓冲。
                    let n = unsafe {
                        libc::recv(
                            sock_fd.raw(),
                            buf.as_mut_ptr().cast::<libc::c_void>(),
                            buf.len(),
                            0,
                        )
                    };
                    if n > 0 {
                        saw_message = true;
                        continue;
                    }
                    break;
                }
                if saw_message {
                    signal.mark_dirty();
                }
            }
            if (fds[0].revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL)) != 0 {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    struct CountingSink {
        count: Arc<AtomicUsize>,
    }

    impl NetworkChangeSink for CountingSink {
        fn on_network_changed(&self) {
            self.count.fetch_add(1, Ordering::AcqRel);
        }
    }

    #[test]
    fn debounce_merges_burst_pulses_and_shuts_down_cleanly() {
        let count = Arc::new(AtomicUsize::new(0));
        let sink = Arc::new(CountingSink {
            count: Arc::clone(&count),
        });
        let (watcher, pulse) = NetworkChangeWatcher::start_with_backend_for_test(
            Duration::from_millis(500),
            sink,
            None,
        )
        .expect("test backend start");

        for _ in 0..8 {
            pulse.trigger();
        }

        let wait_for_count = |expected: usize| {
            let deadline = std::time::Instant::now() + Duration::from_secs(3);
            while std::time::Instant::now() < deadline {
                if count.load(Ordering::Acquire) >= expected {
                    return true;
                }
                thread::sleep(Duration::from_millis(15));
            }
            false
        };

        assert!(wait_for_count(1), "防抖窗口到期后应收到第 1 次合并回调");
        // 再静默观察一段时间，确认该批脉冲没有被拆成多次触发。
        thread::sleep(Duration::from_millis(150));
        assert_eq!(
            count.load(Ordering::Acquire),
            1,
            "防抖窗口内连续突发脉冲应合并为 1 次回调"
        );

        // 第二批脉冲应再次独立触发。
        pulse.trigger();
        assert!(wait_for_count(2), "第二批脉冲应在防抖后触发第 2 次回调");
        assert_eq!(count.load(Ordering::Acquire), 2);

        watcher.shutdown();
    }

    #[test]
    fn start_with_backend_for_test_reports_structured_error_without_panic() {
        let count = Arc::new(AtomicUsize::new(0));
        let sink = Arc::new(CountingSink {
            count: Arc::clone(&count),
        });
        let err = NetworkChangeWatcher::start_with_backend_for_test(
            Duration::from_millis(300),
            sink,
            Some(PlatformError::io(
                "模拟受限环境路由套接字失败",
                std::io::Error::from(std::io::ErrorKind::PermissionDenied),
            )),
        )
        .err()
        .expect("must return structured error");
        assert!(
            matches!(&err, PlatformError::Io { source, .. } if source.kind()==std::io::ErrorKind::PermissionDenied)
        );
        assert!(!err.to_string().contains("模拟受限环境路由套接字失败"));
        assert_eq!(count.load(Ordering::Acquire), 0);
    }

    #[test]
    fn real_platform_watcher_initializes_and_stops_idempotently_under_churn() {
        let count = Arc::new(AtomicUsize::new(0));
        let sink = Arc::new(CountingSink {
            count: Arc::clone(&count),
        });

        for _ in 0..5 {
            match NetworkChangeWatcher::start(Duration::from_millis(300), Arc::clone(&sink) as _) {
                Ok(watcher) => {
                    thread::sleep(Duration::from_millis(20));
                    watcher.shutdown();
                }
                Err(err) => {
                    // 极少数受限沙箱容器可能禁用 AF_NETLINK，必须返回结构化错误而非 panic。
                    let msg = err.to_string();
                    assert!(!msg.is_empty());
                }
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_half_init_failure_cancels_first_handle_before_freeing_context() {
        use std::sync::atomic::AtomicBool;
        use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, HANDLE, NO_ERROR};

        let signal = Arc::new(DebounceSignal::new());
        let canceled = Arc::new(AtomicBool::new(false));
        let canceled_ref = Arc::clone(&canceled);
        let fake_handle = std::ptr::dangling_mut::<core::ffi::c_void>() as HANDLE;

        let res = windows_impl::start_windows_backend_with_ops(
            signal,
            |_ctx, out| {
                // SAFETY: `out` 为调用方传入的有效栈句柄槽位指针。
                unsafe { *out = fake_handle };
                NO_ERROR
            },
            |_ctx, _out| ERROR_ACCESS_DENIED,
            move |h| {
                assert_eq!(h, fake_handle);
                canceled_ref.store(true, Ordering::Release);
                NO_ERROR
            },
        );
        assert!(res.is_err());
        assert!(
            canceled.load(Ordering::Acquire),
            "第二个注册失败时必须先 CancelMibChangeNotify2 撤销首个句柄"
        );
    }
}
