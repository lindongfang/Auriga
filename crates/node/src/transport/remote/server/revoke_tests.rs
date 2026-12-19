//! RVGB-003/004：只替代准入后的双向通道与网络，实际编码、读写和收尾走生产帧泵。
use std::pin::Pin;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::{Context, Poll};
use std::time::Instant;

use futures_util::FutureExt as _;
use tokio::io::{AsyncRead, AsyncWrite, DuplexStream, ReadBuf, duplex};

use super::*;

const GRACE: Duration = Duration::from_millis(500);
const SCHEDULING_SLACK: Duration = Duration::from_millis(60);

#[derive(Default)]
struct Progress {
    read: AtomicUsize,
    written: AtomicUsize,
    failed: AtomicUsize,
}

struct Observed(DuplexStream, Arc<Progress>);

impl AsyncRead for Observed {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let before = buf.filled().len();
        let result = Pin::new(&mut self.0).poll_read(cx, buf);
        self.1
            .read
            .fetch_add(buf.filled().len() - before, Ordering::Relaxed);
        result
    }
}

impl AsyncWrite for Observed {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        let result = Pin::new(&mut self.0).poll_write(cx, buf);
        match &result {
            Poll::Ready(Ok(n)) => {
                self.1.written.fetch_add(*n, Ordering::Relaxed);
            }
            Poll::Ready(Err(_)) => {
                self.1.failed.fetch_add(1, Ordering::Relaxed);
            }
            Poll::Pending => {}
        }
        result
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.0).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.0).poll_shutdown(cx)
    }
}

fn summary(revision: u64) -> ServerFrame {
    ServerFrame::WatchUpdate {
        subscription_id: "summary".into(),
        revision,
        state: auriga_protocol::WatchState::SessionsSummary(Vec::new()),
    }
}

fn goodbye(reason: DisconnectReason) -> ServerFrame {
    ServerFrame::Goodbye { reason }
}

fn text(frame: &impl serde::Serialize) -> Message {
    Message::Text(serde_json::to_string(frame).expect("合成帧").into())
}

// 测试持有帧泵，显式推进到 Pending 后才切换状态，不依靠后台任务的调度顺序。
struct Connection {
    pump: Pin<Box<dyn Future<Output = ()>>>,
    peer: WebSocketStream<DuplexStream>,
    up: mpsc::Receiver<ClientFrame>,
    down: mpsc::Sender<ServerFrame>,
    host: watch::Sender<Option<Instant>>,
    shutdown: CancellationToken,
    invalidated: CancellationToken,
    revoked: Arc<OnceLock<Instant>>,
    progress: Arc<Progress>,
}

impl Connection {
    async fn new(bytes: usize, slots: usize) -> Self {
        let (server, client) = duplex(bytes);
        let progress = Arc::new(Progress::default());
        let mut ws = WebSocketStream::from_raw_socket(
            Observed(server, progress.clone()),
            Role::Server,
            None,
        )
        .await;
        let peer = WebSocketStream::from_raw_socket(client, Role::Client, None).await;
        let (tx, up) = mpsc::channel(1);
        let (down, rx) = mpsc::channel(slots);
        let shutdown = CancellationToken::new();
        let stop = shutdown.clone();
        let invalidated = CancellationToken::new();
        let revoked = Arc::new(OnceLock::new());
        let state = revoked.clone();
        let (host, host_shutdown) = watch::channel(None);
        let channel = RemoteWsChannel {
            tx,
            rx,
            host_shutdown,
            invalidated: invalidated.clone(),
            check: Box::new(move || state.get().map(|&at| (DisconnectReason::DeviceRevoked, at))),
        };
        let pump = Box::pin(async move {
            pump_ws(
                &mut ws,
                channel,
                &stop,
                RemoteGatewayConfig::default(),
                #[cfg(feature = "test-support")]
                "rvgb",
            )
            .await;
        });
        Self {
            pump,
            peer,
            up,
            down,
            host,
            shutdown,
            invalidated,
            revoked,
            progress,
        }
    }

    fn pending(&mut self, written: usize) {
        assert!(self.pump.as_mut().now_or_never().is_none(), "帧泵提前退出");
        assert_eq!(self.progress.written.load(Ordering::Relaxed), written);
    }

    fn revoke(&self) -> Instant {
        let start = *self.revoked.get_or_init(Instant::now);
        self.invalidated.cancel();
        start
    }

    async fn send(&mut self, msg: Message) {
        tokio::select! {
            () = &mut self.pump => panic!("上行时帧泵提前退出"),
            result = self.peer.send(msg) => assert!(result.is_ok()),
            () = tokio::time::sleep(Duration::from_secs(1)) => panic!("上行超时"),
        }
    }

    async fn receive(mut self, prefix: Option<Message>, reason: DisconnectReason) {
        let read = async {
            for expected in prefix
                .into_iter()
                .chain([text(&goodbye(reason)), Message::Close(None)])
            {
                assert!(
                    matches!(self.peer.next().await, Some(Ok(msg)) if msg == expected),
                    "实收帧缺失、重复或顺序错误"
                );
            }
            assert!(self.peer.flush().await.is_ok());
            assert!(self.peer.next().await.is_none());
        };
        tokio::time::timeout(Duration::from_secs(1), async {
            tokio::join!(self.pump, read)
        })
        .await
        .expect("未完成告别及关闭");
        assert!(self.up.is_closed() && self.down.is_closed());
        eprintln!("rvgb received goodbye={reason:?} close=1");
    }

    // 整个等待期间保留对端且绝不读数据。仅断言写端进度和退出，不推断客户端收件。
    async fn stalled(mut self, stage: &str, start: Instant, budget: Duration) {
        let deadline = start + budget;
        let written = self.progress.written.load(Ordering::Relaxed);
        eprintln!(
            "rvgb {stage} written={written} remaining={:?}",
            deadline.saturating_duration_since(Instant::now())
        );
        tokio::time::timeout_at((deadline + SCHEDULING_SLACK).into(), &mut self.pump)
            .await
            .expect("停读超过共用收尾期限");
        let end = Instant::now();
        eprintln!(
            "rvgb {stage} elapsed={:?} overshoot={:?}",
            end.duration_since(start),
            end.saturating_duration_since(deadline)
        );
        assert!(end <= deadline + SCHEDULING_SLACK);
        assert_eq!(self.progress.written.load(Ordering::Relaxed), written);
        assert_eq!(self.progress.failed.load(Ordering::Relaxed), 0);
        assert!(self.up.is_closed() && self.down.is_closed());
        drop(self.peer);
    }
}

#[tokio::test]
async fn rvgb_003_revoked_before_shutdown_or_before_broadcast() {
    for slots in [1, 2] {
        for broadcast in [true, false] {
            let mut conn = Connection::new(512, slots).await;
            conn.pending(0);
            conn.down.try_send(summary(1)).expect("摘要入队");
            assert_eq!(conn.down.capacity(), slots - 1);
            if broadcast {
                conn.revoke();
                conn.shutdown.cancel();
            } else {
                // 写前复核已能看见旧授权失效，但广播尚未调度。
                conn.revoked.set(Instant::now()).expect("首次失效");
            }
            conn.receive(None, DisconnectReason::DeviceRevoked).await;
        }
    }
}

#[tokio::test]
async fn rvgb_003_shutdown_drain_rechecks_before_writing_data_or_goodbye() {
    for next in [summary(1), goodbye(DisconnectReason::HostShutdown)] {
        let mut conn = Connection::new(512, 1).await;
        conn.shutdown.cancel();
        conn.pending(0);
        assert!(conn.up.is_closed(), "已进入停机排空");
        conn.down.try_send(next).expect("排空中入队");
        conn.revoked.set(Instant::now()).expect("首次失效");
        conn.receive(None, DisconnectReason::DeviceRevoked).await;
    }
}

#[tokio::test]
async fn rvgb_003_started_shutdown_goodbye_is_final() {
    for revoke in [false, true] {
        let mut conn = Connection::new(1, 2).await;
        conn.down
            .try_send(goodbye(DisconnectReason::HostShutdown))
            .expect("停机告别");
        conn.down.try_send(summary(1)).expect("尾帧");
        conn.shutdown.cancel();
        conn.pending(1);
        if revoke {
            conn.revoke();
            conn.revoke();
        }
        conn.receive(None, DisconnectReason::HostShutdown).await;
    }
}

#[tokio::test]
async fn rvgb_003_late_revocation_does_not_restart_shutdown_deadline() {
    let mut conn = Connection::new(1, 1).await;
    conn.down
        .try_send(goodbye(DisconnectReason::HostShutdown))
        .expect("停机告别");
    let start = Instant::now();
    conn.shutdown.cancel();
    conn.pending(1);
    assert!(
        tokio::time::timeout(Duration::from_millis(200), &mut conn.pump)
            .await
            .is_err()
    );
    conn.revoke();
    conn.revoke();
    conn.stalled("shutdown", start, GRACE).await;
}

#[tokio::test]
async fn rvgb_004_interrupts_full_uplink_and_rechecks_failed_handoff() {
    for close_receiver in [false, true] {
        let mut conn = Connection::new(512, 1).await;
        for id in ["first", "blocked"] {
            let before = conn.progress.read.load(Ordering::Relaxed);
            conn.send(text(&ClientFrame::Unsubscribe {
                subscription_id: id.into(),
            }))
            .await;
            conn.pending(0);
            assert!(conn.progress.read.load(Ordering::Relaxed) > before);
            assert_eq!(conn.up.len(), 1);
        }
        conn.down.try_send(summary(1)).expect("待发摘要");
        conn.pending(0);
        if close_receiver {
            conn.revoked.set(Instant::now()).expect("首次失效");
            conn.up.close();
        } else {
            conn.revoke();
        }
        conn.receive(None, DisconnectReason::DeviceRevoked).await;
    }
}

#[tokio::test]
async fn rvgb_004_partial_business_frame_finishes_once_then_goodbye() {
    for shutdown in [false, true] {
        let mut conn = Connection::new(1, 2).await;
        conn.down.try_send(summary(1)).expect("在途摘要");
        conn.down.try_send(summary(2)).expect("排队摘要");
        if shutdown {
            conn.shutdown.cancel();
        }
        conn.pending(1);
        conn.revoke();
        conn.pending(1);
        conn.receive(Some(text(&summary(1))), DisconnectReason::DeviceRevoked)
            .await;
    }
}

#[tokio::test]
async fn rvgb_004_pong_recovers_or_times_out_without_peer_reading() {
    for resume in [true, false] {
        let mut conn = Connection::new(1, 1).await;
        let payload = Bytes::from_static(b"rvgb");
        conn.send(Message::Ping(payload.clone())).await;
        conn.pending(1);
        let start = conn.revoke();
        if resume {
            conn.receive(
                Some(Message::Pong(payload)),
                DisconnectReason::DeviceRevoked,
            )
            .await;
        } else {
            conn.stalled("pong", start, GRACE).await;
        }
    }
}

#[tokio::test]
async fn rvgb_004_business_goodbye_and_close_writes_stay_blocked_until_exit() {
    // 合成 Goodbye 为无掩码短文本，帧头占两字节。额外一字节将 Close 截在帧头内。
    let payload = text(&goodbye(DisconnectReason::DeviceRevoked)).len();
    assert!(payload < 126);
    for (stage, bytes) in [("business", 1), ("goodbye", 1), ("close", payload + 3)] {
        let mut conn = Connection::new(bytes, 1).await;
        if stage == "business" {
            conn.down.try_send(summary(1)).expect("在途摘要");
            conn.pending(1);
        }
        let start = conn.revoke();
        conn.pending(bytes);
        conn.stalled(stage, start, GRACE).await;
    }
}

#[tokio::test]
async fn rvgb_004_close_reply_wait_uses_remaining_budget_and_never_exceeds_150ms() {
    for age in [Duration::ZERO, Duration::from_millis(430)] {
        let mut conn = Connection::new(512, 1).await;
        // 首次失效时间已记录，模拟唤醒延迟，令剩余时间短于完整关闭应答窗口。
        let start = Instant::now();
        conn.revoked
            .set(start.checked_sub(age).unwrap())
            .expect("首次失效");
        conn.revoke();
        let payload = text(&goodbye(DisconnectReason::DeviceRevoked)).len();
        conn.pending(payload + 4);
        conn.stalled(
            "close-reply",
            start,
            GRACE
                .checked_sub(age)
                .unwrap()
                .min(Duration::from_millis(150)),
        )
        .await;
    }
}

#[tokio::test]
async fn rvgb_004_expired_before_writing_or_disconnected_during_send() {
    let conn = Connection::new(512, 1).await;
    conn.revoked
        .set(Instant::now().checked_sub(GRACE).unwrap())
        .expect("已到期");
    conn.revoke();
    conn.stalled("expired", Instant::now(), Duration::ZERO)
        .await;

    for partial in [false, true] {
        let mut conn = Connection::new(1, 1).await;
        if partial {
            conn.down.try_send(summary(1)).expect("在途摘要");
            conn.pending(1);
        }
        drop(conn.peer);
        conn.revoked.set(Instant::now()).expect("首次失效");
        conn.invalidated.cancel();
        tokio::time::timeout(Duration::from_millis(200), conn.pump)
            .await
            .expect("断开须直接退出");
        assert_eq!(
            conn.progress.failed.load(Ordering::Relaxed),
            1,
            "失败后不可重试或复用"
        );
        assert_eq!(
            conn.progress.written.load(Ordering::Relaxed),
            usize::from(partial)
        );
        assert!(conn.up.is_closed() && conn.down.is_closed());
    }
}

#[tokio::test]
async fn rvgb_004_partial_data_goodbye_and_close_share_the_original_deadline() {
    let mut conn = Connection::new(1, 1).await;
    conn.down.try_send(summary(1)).expect("在途摘要");
    conn.pending(1);
    let start = conn.revoke();
    let mut written = 1;
    for (stage, expected) in [
        ("business", text(&summary(1))),
        ("goodbye", text(&goodbye(DisconnectReason::DeviceRevoked))),
    ] {
        assert!(expected.len() < 126);
        assert!(
            tokio::time::timeout(Duration::from_millis(100), &mut conn.pump)
                .await
                .is_err(),
            "期限内恢复可写前过早放弃在途帧"
        );
        tokio::select! {
            () = &mut conn.pump => panic!("读取期间帧泵提前退出"),
            msg = conn.peer.next() => assert!(matches!(msg, Some(Ok(frame)) if frame == expected)),
            () = tokio::time::sleep(Duration::from_secs(1)) => panic!("恢复读取超时"),
        }
        // 读完当前短帧后停在下一帧首字节，最后一次恰好阻塞在 Close 写入中。
        written += expected.len() + 2;
        tokio::task::yield_now().await;
        conn.pending(written);
        eprintln!(
            "rvgb {stage} received=1 written={written} remaining={:?}",
            GRACE.saturating_sub(start.elapsed())
        );
    }
    conn.stalled("close-after-resume", start, GRACE).await;
}

#[tokio::test]
async fn rvgb_003_host_shutdown_while_uplink_is_full_preserves_goodbye() {
    for signal_first in [false, true] {
        let mut conn = Connection::new(512, 2).await;
        for id in ["first", "blocked"] {
            let before = conn.progress.read.load(Ordering::Relaxed);
            conn.send(text(&ClientFrame::Unsubscribe {
                subscription_id: id.into(),
            }))
            .await;
            conn.pending(0);
            assert!(conn.progress.read.load(Ordering::Relaxed) > before);
            assert_eq!(conn.up.len(), 1);
        }
        // 网关仍在运行。分别模拟入口先关闭上行、宿主先唤醒受阻写端。
        if signal_first {
            conn.host.send(Some(Instant::now() + GRACE)).unwrap();
            conn.down.try_send(summary(1)).unwrap();
        } else {
            conn.up.close();
        }
        conn.down
            .try_send(goodbye(DisconnectReason::HostShutdown))
            .unwrap();
        conn.receive(
            signal_first.then(|| text(&summary(1))),
            DisconnectReason::HostShutdown,
        )
        .await;
    }
}

tokio::task_local! {
    pub(super) static BEFORE_HANDOFF: Box<dyn Fn()>;
}

#[tokio::test]
async fn rvgb_003_shutdown_between_stop_poll_and_failed_handoff() {
    for revoked in [false, true] {
        let mut conn = Connection::new(512, 2).await;
        let host = conn.host.clone();
        let down = conn.down.clone();
        let cause = conn.revoked.clone();
        // 只推进对端。上行发送必失败，在停机分支刚返回 Pending 后才发布截止点。
        conn.peer
            .send(text(&ClientFrame::Unsubscribe {
                subscription_id: "pending".into(),
            }))
            .await
            .unwrap();
        conn.up.close();
        let race = move || {
            host.send(Some(Instant::now() + GRACE)).unwrap();
            down.try_send(summary(1)).unwrap();
            down.try_send(goodbye(DisconnectReason::HostShutdown))
                .unwrap();
            if revoked {
                cause.set(Instant::now()).unwrap();
            }
        };
        let expected = if revoked {
            conn.receive(None, DisconnectReason::DeviceRevoked)
        } else {
            conn.receive(Some(text(&summary(1))), DisconnectReason::HostShutdown)
        };
        BEFORE_HANDOFF.scope(Box::new(race), expected).await;
    }
}
