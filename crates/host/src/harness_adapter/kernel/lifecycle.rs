//! 协议中立的会话泵故障归一化与任务停机收口辅助原语。

use std::time::Duration;

use auriga_contract::ContractErrorCategory;
use auriga_control_plane::ports::harness::HarnessStreamEvent;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

/// 会话消息泵向上层反馈的可恢复或致命归一化错误载体。
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct PumpFailure {
    /// 对外契约错误分类。
    pub category: ContractErrorCategory,
    /// 已脱敏的用户可读摘要文本。
    pub message: String,
}

impl PumpFailure {
    /// 构造归一化会话泵错误载体。
    #[must_use]
    pub(crate) fn new(category: ContractErrorCategory, message: impl Into<String>) -> Self {
        Self {
            category,
            message: message.into(),
        }
    }
}

/// 尽最大努力向上行通道发送流式事件；遇到取消令牌提前终止时安静放弃。
pub(crate) async fn send_stream_event_or_cancel(
    events_tx: &mpsc::Sender<HarnessStreamEvent>,
    event: HarnessStreamEvent,
    stop: &CancellationToken,
) -> bool {
    tokio::select! {
        biased;
        () = stop.cancelled() => false,
        res = events_tx.send(event) => res.is_ok(),
    }
}

/// 按“软取消 + 有限宽限等待 + 到期强制取消”模式回收异步会话泵句柄。
pub(crate) async fn close_pump_task_with_grace(
    task: Option<JoinHandle<bool>>,
    stop: &CancellationToken,
    grace: Duration,
) -> bool {
    let Some(mut handle) = task else {
        return true;
    };
    let waited = tokio::select! {
        res = &mut handle => return res.unwrap_or(false),
        () = tokio::time::sleep(grace) => false,
    };
    if !waited {
        stop.cancel();
        return handle.await.unwrap_or(false);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn close_pump_task_cancels_after_grace_and_returns_handle_result() {
        let stop = CancellationToken::new();
        let stop_child = stop.clone();
        let handle = tokio::spawn(async move {
            stop_child.cancelled().await;
            true
        });
        assert!(close_pump_task_with_grace(Some(handle), &stop, Duration::from_millis(25)).await);
        assert!(stop.is_cancelled());
    }
}
