//! 已握手连接的读写、心跳和主动探活。调用者管理连接代际及重连。
use super::{ConnectFailure, map_goodbye_failure};
use auriga_protocol::{ClientFrame, MAX_CONTROL_FRAME_BYTES, ServerFrame};
use bytes::Bytes;
use futures_util::{SinkExt as _, StreamExt as _};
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

fn classify_ws_read_error(err: &tokio_tungstenite::tungstenite::Error) -> ConnectFailure {
    match err {
        tokio_tungstenite::tungstenite::Error::Capacity(cap) => {
            ConnectFailure::ProtocolIncompatible(format!(
                "protocol_incompatible: 远端消息超过 {MAX_CONTROL_FRAME_BYTES} 字节硬上限 ({cap})"
            ))
        }
        other => ConnectFailure::Network(format!("远程连接读取异常：{other}")),
    }
}

/// 驱动当前连接。主动停止返回 None，其余断开由调用方按原因决定是否重连。
#[allow(clippy::too_many_arguments)]
pub async fn run_ws_pump_loop(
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
                        let Ok(json) = serde_json::to_string(frame.as_ref()) else {
                            return Some(ConnectFailure::ProtocolIncompatible("上行帧编码失败".into()));
                        };
                        if json.len() > MAX_CONTROL_FRAME_BYTES {
                            return Some(ConnectFailure::ProtocolIncompatible("上行帧超限".into()));
                        }
                        Message::Text(json.into())
                    }
                },
                incoming = ws.next() => {
                    let msg = match incoming {
                        Some(Ok(Message::Close(_))) | None => return Some(ConnectFailure::Network("远程节点连接已关闭".into())),
                        Some(Err(err)) => return Some(classify_ws_read_error(&err)),
                        Some(Ok(Message::Binary(_))) => return Some(ConnectFailure::ProtocolIncompatible("协议拒绝非文本控制帧".into())),
                        Some(Ok(Message::Frame(_))) => continue,
                        Some(Ok(msg)) => msg,
                    };
                    last_inbound_ms.store(now(), Ordering::Release);
                    probe_deadline = None;
                    probe_in_flight.store(false, Ordering::Release);
                    match msg {
                        Message::Text(txt) => {
                            let Ok(frame) = serde_json::from_str::<ServerFrame>(txt.as_str()) else {
                                return Some(ConnectFailure::ProtocolIncompatible("收到无法解析的服务端协议帧".into()));
                            };
                            emit(&frame);
                            if let ServerFrame::Goodbye { reason } = frame {
                                return Some(map_goodbye_failure(reason));
                            }
                            continue;
                        }
                        Message::Ping(p) => Message::Pong(p),
                        _ => continue,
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
            match tokio::time::timeout_at(deadline, ws.send(outgoing)).await {
                Err(_) => return Some(probe_timeout_error()),
                Ok(Err(_)) => return Some(ConnectFailure::Network("远程连接写入失败".into())),
                Ok(Ok(())) if ping => {
                    ping_sent_count.fetch_add(1, Ordering::AcqRel);
                }
                Ok(Ok(())) => {}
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
            let pump = tokio::spawn(run_ws_pump_loop(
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
