//! 已握手连接的读写、心跳和主动探活。调用者管理连接代际及重连。
use super::{ConnectFailure, Socket, map_goodbye_failure};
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
    mut ws: Socket,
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
    let mut disconnect_result: Option<ConnectFailure> = None;

    loop {
        tokio::select! {
            biased;
            () = pool_cancel.cancelled() => {
                let _ = tokio::time::timeout(super::CONNECT_TIMEOUT,ws.close(None)).await;
                break;
            }
            () = task_cancel.cancelled() => {
                let _ = tokio::time::timeout(super::CONNECT_TIMEOUT,ws.close(None)).await;
                break;
            }
            () = async {
                if let Some(dl) = probe_deadline {
                    tokio::time::sleep_until(dl).await;
                } else {
                    std::future::pending::<()>().await;
                }
            }, if probe_deadline.is_some() => {
                probe_in_flight.store(false, Ordering::Release);
                let _ = tokio::time::timeout(super::CONNECT_TIMEOUT,ws.close(None)).await;
                disconnect_result = Some(ConnectFailure::Network("远程连接心跳探活超时，判定为半开死连接".to_owned()));
                break;
            }
            _ = ping_ticker.tick() => {
                if let Err(reason) = send_ping_if_idle(&mut ws, &mut probe_deadline, &probe_in_flight, &ping_sent_count, probe_timeout, "发送常规心跳 Ping 失败").await {
                    disconnect_result = Some(reason);
                    break;
                }
            }
            maybe_cmd = cmd_rx.recv() => {
                match handle_ws_outbound_cmd(&mut ws, maybe_cmd, &mut probe_deadline, &probe_in_flight, &ping_sent_count, probe_timeout).await {
                    Ok(true) => {}
                    Ok(false) => break,
                    Err(reason) => {
                        disconnect_result = Some(reason);
                        break;
                    }
                }
            }
            maybe_in = ws.next() => {
                match handle_ws_inbound_msg(&emit, &now, &mut ws, maybe_in, &mut probe_deadline, &last_inbound_ms, &probe_in_flight).await {
                    Ok(()) => {}
                    Err(reason) => {
                        disconnect_result = Some(reason);
                        break;
                    }
                }
            }
        }
    }

    disconnect_result
}

async fn send_ping_if_idle(
    ws: &mut Socket,
    probe_deadline: &mut Option<tokio::time::Instant>,
    probe_in_flight: &AtomicBool,
    ping_sent_count: &AtomicU64,
    probe_timeout: Duration,
    err_msg: &'static str,
) -> Result<(), ConnectFailure> {
    if probe_deadline.is_none() {
        if ws.send(Message::Ping(Bytes::new())).await.is_err() {
            return Err(ConnectFailure::Network(err_msg.to_owned()));
        }
        ping_sent_count.fetch_add(1, Ordering::AcqRel);
        probe_in_flight.store(true, Ordering::Release);
        *probe_deadline = Some(tokio::time::Instant::now() + probe_timeout);
    }
    Ok(())
}

async fn handle_ws_outbound_cmd(
    ws: &mut Socket,
    maybe_cmd: Option<NodeCommandControl>,
    probe_deadline: &mut Option<tokio::time::Instant>,
    probe_in_flight: &AtomicBool,
    ping_sent_count: &AtomicU64,
    probe_timeout: Duration,
) -> Result<bool, ConnectFailure> {
    match maybe_cmd {
        Some(NodeCommandControl::SendFrame(frame)) => {
            let json = serde_json::to_string(frame.as_ref())
                .map_err(|_| ConnectFailure::ProtocolIncompatible("上行帧编码失败".into()))?;
            if json.len() > MAX_CONTROL_FRAME_BYTES {
                return Err(ConnectFailure::ProtocolIncompatible("上行帧超限".into()));
            }
            if ws.send(Message::Text(json.into())).await.is_err() {
                return Err(ConnectFailure::Network("发送上行协议帧失败".to_owned()));
            }
            Ok(true)
        }
        Some(NodeCommandControl::ProbeNow) => {
            send_ping_if_idle(
                ws,
                probe_deadline,
                probe_in_flight,
                ping_sent_count,
                probe_timeout,
                "发送探活 Ping 失败",
            )
            .await?;
            Ok(true)
        }
        None => {
            let _ = tokio::time::timeout(super::CONNECT_TIMEOUT, ws.close(None)).await;
            Ok(false)
        }
    }
}

async fn handle_ws_inbound_msg(
    emit: &impl Fn(&ServerFrame),
    now: &impl Fn() -> u64,
    ws: &mut Socket,
    maybe_in: Option<Result<Message, tokio_tungstenite::tungstenite::Error>>,
    probe_deadline: &mut Option<tokio::time::Instant>,
    last_inbound_ms: &AtomicU64,
    probe_in_flight: &AtomicBool,
) -> Result<(), ConnectFailure> {
    match maybe_in {
        Some(Ok(Message::Text(txt))) => {
            last_inbound_ms.store(now(), Ordering::Release);
            *probe_deadline = None;
            probe_in_flight.store(false, Ordering::Release);
            let Ok(frame) = serde_json::from_str::<ServerFrame>(txt.as_str()) else {
                return Err(ConnectFailure::ProtocolIncompatible(
                    "收到无法解析的服务端协议帧".to_owned(),
                ));
            };
            emit(&frame);
            if let ServerFrame::Goodbye { reason } = frame {
                let fail = map_goodbye_failure(reason);
                let _ = tokio::time::timeout(super::CONNECT_TIMEOUT, ws.close(None)).await;
                return Err(fail);
            }
            Ok(())
        }
        Some(Ok(Message::Pong(_))) => {
            last_inbound_ms.store(now(), Ordering::Release);
            *probe_deadline = None;
            probe_in_flight.store(false, Ordering::Release);
            Ok(())
        }
        Some(Ok(Message::Ping(p))) => {
            last_inbound_ms.store(now(), Ordering::Release);
            *probe_deadline = None;
            probe_in_flight.store(false, Ordering::Release);
            if ws.send(Message::Pong(p)).await.is_err() {
                return Err(ConnectFailure::Network("回复远程 Pong 失败".to_owned()));
            }
            Ok(())
        }
        Some(Ok(Message::Binary(_))) => {
            let _ = tokio::time::timeout(super::CONNECT_TIMEOUT, ws.close(None)).await;
            Err(ConnectFailure::ProtocolIncompatible(
                "协议拒绝非文本控制帧".to_owned(),
            ))
        }
        Some(Ok(Message::Frame(_))) => Ok(()),
        Some(Ok(Message::Close(_))) | None => {
            Err(ConnectFailure::Network("远程节点连接已关闭".to_owned()))
        }
        Some(Err(err)) => Err(classify_ws_read_error(&err)),
    }
}
