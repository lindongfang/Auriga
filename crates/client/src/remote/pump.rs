//! 已握手连接的读写、心跳和主动探活。调用者管理连接代际及重连。
use super::{ConnectFailure, map_goodbye_failure};
use auriga_protocol::{ClientFrame, ServerFrame};
use bytes::Bytes;
use futures_util::StreamExt as _;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;
use tokio_util::sync::CancellationToken;

/// 仅作用于当前已握手连接。
#[derive(Debug)]
pub enum NodeCommandControl {
    SendFrame(Box<ClientFrame>),
    ProbeNow,
}

/// 驱动当前连接。主动停止返回 None，其余断开由调用方按原因决定是否重连。
#[allow(clippy::too_many_arguments)]
pub async fn run_ws_pump_loop(
    emit: impl Fn(&ServerFrame),
    now: impl Fn() -> u64,
    connection: super::RemoteConnection,
    cmd_rx: mpsc::Receiver<NodeCommandControl>,
    pool_cancel: CancellationToken,
    task_cancel: CancellationToken,
    last_inbound_ms: Arc<AtomicU64>,
    probe_in_flight: Arc<AtomicBool>,
    ping_sent_count: Arc<AtomicU64>,
    ping_interval: Duration,
    probe_timeout: Duration,
) -> Option<ConnectFailure> {
    let Some(ws) = connection.inner else {
        return Some(ConnectFailure::Network("连接已释放".into()));
    };
    drive(
        emit,
        now,
        ws,
        cmd_rx,
        pool_cancel,
        task_cancel,
        last_inbound_ms,
        probe_in_flight,
        ping_sent_count,
        ping_interval,
        probe_timeout,
    )
    .await
}
#[allow(clippy::too_many_arguments)]
async fn drive(
    emit: impl Fn(&ServerFrame),
    now: impl Fn() -> u64,
    mut ws: tokio_tungstenite::WebSocketStream<
        impl tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
    >,
    mut cmd_rx: mpsc::Receiver<NodeCommandControl>,
    pool_cancel: CancellationToken,
    task_cancel: CancellationToken,
    last_inbound_ms: Arc<AtomicU64>,
    probe_in_flight: Arc<AtomicBool>,
    ping_sent_count: Arc<AtomicU64>,
    ping_interval: Duration,
    probe_timeout: Duration,
) -> Option<ConnectFailure> {
    let ping_interval = ping_interval.max(Duration::from_millis(1));
    let mut ping_ticker =
        tokio::time::interval_at(tokio::time::Instant::now() + ping_interval, ping_interval);
    ping_ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut probe_deadline: Option<tokio::time::Instant> = None;
    let result = async {
        loop {
            let outgoing = tokio::select! {
                biased;
                () = async {
                    if let Some(dl) = probe_deadline {
                        tokio::time::sleep_until(dl).await;
                    } else {
                        std::future::pending::<()>().await;
                    }
                } => return Some(probe_timeout_error()),
                _ = ping_ticker.tick() => Message::Ping(Bytes::new()),
                cmd = cmd_rx.recv() => match cmd {
                    None => return None,
                    Some(NodeCommandControl::ProbeNow) => Message::Ping(Bytes::new()),
                    Some(NodeCommandControl::SendFrame(frame)) => {
                        match super::encode(&frame) {
                            Ok(message) => message,
                            Err(failure) => return Some(failure),
                        }
                    }
                },
                incoming = ws.next() => {
                    let msg = match super::decode(incoming) {
                        Ok(msg) => msg,
                        Err(failure) => return Some(failure),
                    };
                    last_inbound_ms.store(now(), Ordering::Release);
                    probe_deadline = None;
                    probe_in_flight.store(false, Ordering::Release);
                    match msg {
                        super::Inbound::Frame(frame) => {
                            if matches!(*frame,ServerFrame::Welcome{..}) {
                                return Some(ConnectFailure::ProtocolIncompatible("重复握手响应".into()));
                            }
                            emit(&frame);
                            if let ServerFrame::Goodbye { reason } = *frame {
                                return Some(map_goodbye_failure(reason));
                            }
                            continue;
                        }
                        super::Inbound::Ping(p) => Message::Pong(p),
                        super::Inbound::Pong => continue,
                    }
                }
            };
            let ping = outgoing.is_ping();
            if ping && probe_deadline.is_some() {
                continue;
            }
            let deadline =
                probe_deadline.unwrap_or_else(|| tokio::time::Instant::now() + probe_timeout);
            if ping {
                probe_deadline = Some(deadline);
                probe_in_flight.store(true, Ordering::Release);
            }
            if let Err(failure) = super::write_message(&mut ws, outgoing, deadline).await {
                return Some(failure);
            }
            if ping {
                ping_sent_count.fetch_add(1, Ordering::AcqRel);
            }
        }
    };
    // 取消包含正在等待的写入，直接释放半开流。
    let failure = tokio::select! {
        biased;
        () = pool_cancel.cancelled() => None,
        () = task_cancel.cancelled() => None,
        failure = result => failure,
    };
    probe_in_flight.store(false, Ordering::Release);
    failure
}

fn probe_timeout_error() -> ConnectFailure {
    ConnectFailure::Network("远程连接写入或心跳探活超时".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncReadExt;
    use tokio_tungstenite::{WebSocketStream, tungstenite::protocol::Role};

    #[tokio::test]
    async fn blocked_ping_obeys_timeout_and_cancellation() {
        for cancel in [false, true] {
            let (stream, mut peer) = tokio::io::duplex(1);
            let ws = WebSocketStream::from_raw_socket(stream, Role::Client, None).await;
            let (tx, rx) = mpsc::channel(1);
            tx.send(NodeCommandControl::ProbeNow)
                .await
                .expect("enqueue");
            let stop = CancellationToken::new();
            let probing = Arc::new(AtomicBool::new(false));
            let pump = tokio::spawn(drive(
                |_| {},
                || 0,
                ws,
                rx,
                CancellationToken::new(),
                stop.clone(),
                Arc::new(AtomicU64::new(0)),
                probing.clone(),
                Arc::new(AtomicU64::new(0)),
                Duration::from_secs(60),
                if cancel {
                    Duration::from_secs(60)
                } else {
                    Duration::from_millis(100)
                },
            ));
            tokio::time::timeout(Duration::from_secs(1), peer.read_u8())
                .await
                .expect("write started")
                .expect("ping header");
            if cancel {
                stop.cancel();
            }
            let result = tokio::time::timeout(Duration::from_secs(1), pump)
                .await
                .expect("pump stuck in write")
                .expect("join");
            if cancel {
                assert!(result.is_none());
            } else {
                assert!(matches!(result, Some(ConnectFailure::Network(_))));
            }
            assert!(!probing.load(Ordering::Acquire));
        }
    }
}
