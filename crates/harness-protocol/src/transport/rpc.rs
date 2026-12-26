//! L1 JSON-RPC 传输组合体：将 [`StdioPipeRuntime`] 与 [`RpcRouter`] 绑定为统一连接传输底座。

use std::sync::Arc;

use auriga_platform::process::ManagedProcessRegistry;
use tokio::runtime::Handle;
use tokio::sync::watch;

use crate::error::DriverError;
use crate::transport::router::{RpcRouter, StdinWriterQueue};
use crate::transport::runtime::{StdioPipeConfig, StdioPipeHandler, StdioPipeRuntime};

struct RpcPipeHandler<H> {
    router: Arc<RpcRouter>,
    inner: H,
}

impl<H: StdioPipeHandler> StdioPipeHandler for RpcPipeHandler<H> {
    fn on_frame(&mut self, frame: &[u8]) -> Result<(), DriverError> {
        self.inner.on_frame(frame)
    }

    fn on_closed(&mut self, error: &DriverError) {
        self.router.fail_pending();
        self.inner.on_closed(error);
    }
}

/// 组合 [`StdioPipeRuntime`] 与 [`RpcRouter`] 的 JSON-RPC 传输层。
pub struct RpcTransport {
    runtime: StdioPipeRuntime,
    router: Arc<RpcRouter>,
}

impl RpcTransport {
    /// 拉起受管进程、启动三线程管道并绑定 [`RpcRouter`]。
    ///
    /// # Errors
    ///
    /// 子进程或管道线程启动失败时自动强杀进程树并返回 [`DriverError`]。
    pub async fn spawn<F, H>(
        registry: Arc<ManagedProcessRegistry>,
        config: StdioPipeConfig,
        build_handler: F,
    ) -> Result<Self, DriverError>
    where
        F: FnOnce(Handle, Arc<RpcRouter>) -> H,
        H: StdioPipeHandler,
    {
        let mut built_router: Option<Arc<RpcRouter>> = None;
        let runtime = StdioPipeRuntime::spawn(registry, config, |ctx| {
            let router = Arc::new(RpcRouter::from_pipe_context(ctx));
            built_router = Some(Arc::clone(&router));
            let inner = build_handler(ctx.runtime_handle().clone(), Arc::clone(&router));
            RpcPipeHandler { router, inner }
        })
        .await?;

        let Some(router) = built_router else {
            let _ = runtime.shutdown().await;
            return Err(DriverError::ProcessSpawnFailed {
                reason: "未能初始化 RPC 传输路由器".to_owned(),
            });
        };

        Ok(Self { runtime, router })
    }

    /// 返回关联的 RPC 路由器。
    #[must_use]
    pub fn router(&self) -> &Arc<RpcRouter> {
        &self.router
    }

    /// 返回底层受管 stdio 管道运行时。
    #[must_use]
    pub fn runtime(&self) -> &StdioPipeRuntime {
        &self.runtime
    }

    /// 返回绑定 `stdin` 有界写队列。
    #[must_use]
    pub fn stdin_queue(&self) -> &StdinWriterQueue {
        self.router.stdin_queue()
    }

    /// 订阅当前在途反向请求计数。
    #[must_use]
    pub fn subscribe_pending_permissions(&self) -> watch::Receiver<usize> {
        self.router.subscribe_pending_permissions()
    }

    /// 返回当前锁存或诊断推导的传输错误。
    #[must_use]
    pub fn transport_error(&self) -> DriverError {
        self.router.transport_error()
    }

    /// 返回受管子进程 PID（未停机前）。
    #[must_use]
    pub fn pid(&self) -> Option<u32> {
        self.runtime.pid()
    }

    /// 非阻塞检查当前是否仍有未释放的待决出站 RPC 请求槽位。
    #[must_use]
    pub fn has_pending_requests(&self) -> bool {
        self.router.has_pending()
    }

    /// 检查底层传输管道与受管子进程句柄是否仍处于活跃可用状态。
    #[must_use]
    pub fn is_alive(&self) -> bool {
        self.runtime.is_alive()
    }

    /// 校验出站帧并投入写入队列。
    ///
    /// # Errors
    ///
    /// 超限、含裸换行符或传输已关闭时返回 [`DriverError`]。
    pub fn send_line(&self, bytes: Vec<u8>) -> Result<(), DriverError> {
        self.runtime.send_line(bytes)
    }

    /// 确定性关闭传输、排空待决请求并回收进程树与三线程。
    ///
    /// # Errors
    ///
    /// 进程树回收失败或超时时返回 [`DriverError::ShutdownFailed`]。
    pub async fn shutdown(&self) -> Result<(), DriverError> {
        self.runtime
            .shutdown_with(|| self.router.fail_pending())
            .await
    }
}

impl Drop for RpcTransport {
    fn drop(&mut self) {
        self.router.cancel_token().cancel();
        self.router.stdin_queue().close();
        self.router.fail_pending();
    }
}
