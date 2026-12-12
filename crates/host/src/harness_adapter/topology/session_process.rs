//! 单会话独占受管进程（`SessionProcess`）建连、握手与短命只读/删除操作闭包辅助。
//!
//! 采用三个普通 `pub(crate)` 组合函数而非大泛型 trait，消除重复的停机取消监听与
//! 失败/取消确定性回收胶水代码。

use std::sync::RwLock;

use auriga_contract::ContractErrorCategory;
use auriga_control_plane::ports::harness::BoxFuture;
use auriga_platform::env::LoginEnvSnapshot;
use tokio_util::sync::CancellationToken;

use crate::harness_adapter::descriptor::HarnessDescriptor;
use crate::harness_adapter::spi::DriverRuntimeConfig;
use crate::harness_adapter::{HarnessCommandSpec, HarnessRegistryConfig};

/// 统一解析后的单会话子进程启动命令规格与生效登录环境快照。
#[derive(Clone, Debug)]
pub(crate) struct ResolvedSessionLaunch {
    /// 经过禁用态检查、自定义覆盖与环境变量优先级裁决的命令规格。
    pub command: HarnessCommandSpec,
    /// 本次建连绑定捕获到的登录环境变量快照。
    pub login_env: LoginEnvSnapshot,
}

/// 1. 统一解析启用态、命令规格、参数与登录环境快照。
///
/// 先异步捕获登录环境，随后在同步词法块内短持 `commands` 读锁并立即释放，绝不跨 `.await`。
///
/// # Errors
///
/// 命令读锁异常返回 [`ContractErrorCategory::InternalUnavailable`]；
/// 驱动未启用或命令不可用/非法时透传 [`HarnessDescriptor::resolve_command`] 语义错误。
pub(crate) async fn resolve_session_launch(
    descriptor: &dyn HarnessDescriptor,
    commands: &RwLock<HarnessRegistryConfig>,
    runtime: &DriverRuntimeConfig,
) -> Result<ResolvedSessionLaunch, ContractErrorCategory> {
    let login_env = runtime.login_env.get_or_capture().await;
    let command = {
        let guard = commands
            .read()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        descriptor.resolve_command(&guard, &login_env, &runtime.runtime_store)?
    };
    Ok(ResolvedSessionLaunch { command, login_env })
}

/// 2. 长会话建连：连上后执行握手/建会话，任何失败或停机取消均先释放对连接的借用，再确定性调用 `close` 回收进程。
///
/// 清理路径显式不被 `shutdown.cancelled()` 短路，确保受管子进程组 100% 确定性退出。
///
/// # Errors
///
/// `connect` / `init` 失败返回对应类别，被 `shutdown` 取消时返回 [`ContractErrorCategory::InternalUnavailable`]。
pub(crate) async fn open_session_or_close<C, T, CFut, ClFut, E>(
    shutdown: &CancellationToken,
    connect: impl FnOnce() -> CFut,
    init: impl for<'a> FnOnce(&'a mut C) -> BoxFuture<'a, Result<T, E>>,
    close: impl FnOnce(C) -> ClFut,
) -> Result<(C, T), E>
where
    E: From<ContractErrorCategory>,
    CFut: std::future::Future<Output = Result<C, ContractErrorCategory>>,
    ClFut: std::future::Future<Output = ()>,
{
    if shutdown.is_cancelled() {
        return Err(ContractErrorCategory::InternalUnavailable.into());
    }
    let mut conn = tokio::select! {
        biased;
        () = shutdown.cancelled() => return Err(ContractErrorCategory::InternalUnavailable.into()),
        res = connect() => res?,
    };
    let init_res = {
        let init_fut = init(&mut conn);
        tokio::select! {
            biased;
            () = shutdown.cancelled() => Err(ContractErrorCategory::InternalUnavailable.into()),
            res = init_fut => res,
        }
    };
    match init_res {
        Ok(value) => Ok((conn, value)),
        Err(err) => {
            close(conn).await;
            Err(err)
        }
    }
}

/// 3. 短命只读/删除/探测操作：无论 `op` 成功、失败还是被停机取消，均确定性执行 `close` 回收子进程。
///
/// # Errors
///
/// `connect` / `op` 失败返回对应类别，被 `shutdown` 取消时返回 [`ContractErrorCategory::InternalUnavailable`]。
pub(crate) async fn run_ephemeral_session_op<C, T, CFut, ClFut>(
    shutdown: &CancellationToken,
    connect: impl FnOnce() -> CFut,
    op: impl for<'a> FnOnce(&'a mut C) -> BoxFuture<'a, Result<T, ContractErrorCategory>>,
    close: impl FnOnce(C) -> ClFut,
) -> Result<T, ContractErrorCategory>
where
    CFut: std::future::Future<Output = Result<C, ContractErrorCategory>>,
    ClFut: std::future::Future<Output = ()>,
{
    if shutdown.is_cancelled() {
        return Err(ContractErrorCategory::InternalUnavailable);
    }
    let mut conn = tokio::select! {
        biased;
        () = shutdown.cancelled() => return Err(ContractErrorCategory::InternalUnavailable),
        res = connect() => res?,
    };
    let op_res = {
        let op_fut = op(&mut conn);
        tokio::select! {
            biased;
            () = shutdown.cancelled() => Err(ContractErrorCategory::InternalUnavailable),
            res = op_fut => res,
        }
    };
    close(conn).await;
    op_res
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    struct MockConn {
        closed: Arc<AtomicUsize>,
    }

    #[tokio::test]
    async fn open_session_or_close_closes_only_on_failure_or_cancel() {
        let cancel = CancellationToken::new();
        let closed_ok = Arc::new(AtomicUsize::new(0));
        let (conn, out) = open_session_or_close(
            &cancel,
            || async {
                Ok(MockConn {
                    closed: Arc::clone(&closed_ok),
                })
            },
            |_c| Box::pin(async { Ok::<_, ContractErrorCategory>(42_u32) }),
            |c| async move {
                c.closed.fetch_add(1, Ordering::SeqCst);
            },
        )
        .await
        .expect("init ok");
        assert_eq!(out, 42);
        assert_eq!(closed_ok.load(Ordering::SeqCst), 0);
        drop(conn);

        let closed_err = Arc::new(AtomicUsize::new(0));
        let err = open_session_or_close(
            &cancel,
            || async {
                Ok(MockConn {
                    closed: Arc::clone(&closed_err),
                })
            },
            |_c| Box::pin(async { Err::<u32, _>(ContractErrorCategory::InvalidRequest) }),
            |c| async move {
                c.closed.fetch_add(1, Ordering::SeqCst);
            },
        )
        .await
        .err();
        assert_eq!(err, Some(ContractErrorCategory::InvalidRequest));
        assert_eq!(closed_err.load(Ordering::SeqCst), 1);

        let closed_cancel = Arc::new(AtomicUsize::new(0));
        let cancel2 = CancellationToken::new();
        let cancel_trigger = cancel2.clone();
        let res = open_session_or_close(
            &cancel2,
            || async {
                Ok(MockConn {
                    closed: Arc::clone(&closed_cancel),
                })
            },
            |_c| {
                Box::pin(async move {
                    cancel_trigger.cancel();
                    futures_pending().await;
                    Ok::<u32, ContractErrorCategory>(1)
                })
            },
            |c| async move {
                c.closed.fetch_add(1, Ordering::SeqCst);
            },
        )
        .await;
        assert_eq!(res.err(), Some(ContractErrorCategory::InternalUnavailable));
        assert_eq!(closed_cancel.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn run_ephemeral_session_op_always_closes_exactly_once() {
        let cancel = CancellationToken::new();
        for should_fail in [false, true] {
            let closed = Arc::new(AtomicUsize::new(0));
            let res = run_ephemeral_session_op(
                &cancel,
                || async {
                    Ok(MockConn {
                        closed: Arc::clone(&closed),
                    })
                },
                |_c| {
                    Box::pin(async move {
                        if should_fail {
                            Err(ContractErrorCategory::InternalUnavailable)
                        } else {
                            Ok("ok")
                        }
                    })
                },
                |c| async move {
                    c.closed.fetch_add(1, Ordering::SeqCst);
                },
            )
            .await;
            assert_eq!(res.is_ok(), !should_fail);
            assert_eq!(closed.load(Ordering::SeqCst), 1);
        }

        let closed_cancel = Arc::new(AtomicUsize::new(0));
        let cancel_tok = CancellationToken::new();
        let trigger = cancel_tok.clone();
        let res = run_ephemeral_session_op(
            &cancel_tok,
            || async {
                Ok(MockConn {
                    closed: Arc::clone(&closed_cancel),
                })
            },
            |_c| {
                Box::pin(async move {
                    trigger.cancel();
                    futures_pending().await;
                    Ok::<_, ContractErrorCategory>(())
                })
            },
            |c| async move {
                c.closed.fetch_add(1, Ordering::SeqCst);
            },
        )
        .await;
        assert_eq!(res.err(), Some(ContractErrorCategory::InternalUnavailable));
        assert_eq!(closed_cancel.load(Ordering::SeqCst), 1);
    }

    async fn futures_pending() {
        std::future::pending::<()>().await;
    }
}
