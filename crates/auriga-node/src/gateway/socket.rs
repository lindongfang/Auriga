use super::access::{DENIED, FORBIDDEN, Node, Result, now};
use crate::kernel::store::Grant;
use axum::{
    extract::{
        Query, State, WebSocketUpgrade,
        ws::{CloseFrame, Message, WebSocket},
    },
    http::{HeaderMap, header},
    response::Response,
};
use serde::Deserialize;
use serde_json::json;
use tokio::{
    sync::broadcast,
    time::{Duration, interval, sleep, timeout},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Handshake {
    ticket: String,
}

pub(super) async fn upgrade(
    State(node): State<Node>,
    headers: HeaderMap,
    Query(request): Query<Handshake>,
    ws: WebSocketUpgrade,
) -> Result<Response> {
    if !headers.contains_key(header::ORIGIN) {
        return Err(FORBIDDEN);
    }
    let (grant, revoked) = node.run(move |a| a.redeem(&request.ticket)).await?;
    Ok(ws
        .max_message_size(4096)
        .max_frame_size(4096)
        .on_upgrade(move |socket| listen(socket, node, grant, revoked)))
}

#[derive(Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
enum ClientFrame {
    #[serde(rename = "auth.renew")]
    Renew { access_token: String },
}

async fn renew(node: &Node, frame: &str, grant: &mut Grant) -> Result<()> {
    let ClientFrame::Renew { access_token } = serde_json::from_str(frame).map_err(|_| DENIED)?;
    let next = node.run(move |a| a.authenticate(&access_token)).await?;
    if next.device_id != grant.device_id || grant.expires_at <= now() {
        return Err(DENIED);
    }
    grant.expires_at = next.expires_at;
    Ok(())
}

async fn send(socket: &mut WebSocket, frame: Message) -> bool {
    matches!(
        timeout(Duration::from_secs(2), socket.send(frame)).await,
        Ok(Ok(()))
    )
}

async fn listen(
    mut socket: WebSocket,
    node: Node,
    mut grant: Grant,
    mut revoked: broadcast::Receiver<String>,
) {
    let ready = json!({"type":"ready", "device_id": grant.device_id});
    if !send(&mut socket, Message::Text(ready.to_string().into())).await {
        return;
    }
    let mut heartbeat = interval(Duration::from_secs(25));
    heartbeat.tick().await;
    let mut awaiting_pong = false;
    let code = loop {
        let remaining = grant.expires_at - now();
        if remaining <= 0 {
            break 4001;
        }
        tokio::select! {
            biased;
            event = revoked.recv() => match event {
                Ok(id) if id != grant.device_id => continue,
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    let id = grant.device_id.clone();
                    if !matches!(node.run(move |a| Ok(a.db.active(&id, now())?)).await, Ok(true)) {
                        break 4003;
                    }
                }
                _ => break 4003,
            },
            _ = sleep(Duration::from_secs(remaining as u64)) => break 4001,
            _ = heartbeat.tick() => {
                if awaiting_pong || !send(&mut socket, Message::Ping(Default::default())).await {
                    return;
                }
                awaiting_pong = true;
            }
            frame = socket.recv() => match frame {
                Some(Ok(Message::Text(text))) => {
                    if renew(&node, &text, &mut grant).await.is_err() {
                        break 4001;
                    }
                    let response = json!({"type":"auth.renewed", "expires_at":grant.expires_at});
                    if !send(&mut socket, Message::Text(response.to_string().into())).await {
                        return;
                    }
                }
                Some(Ok(Message::Pong(_))) => awaiting_pong = false,
                Some(Ok(Message::Ping(_))) => {}
                Some(Ok(Message::Binary(_))) => break 1003,
                _ => return,
            }
        }
    };
    let close = CloseFrame {
        code,
        reason: Default::default(),
    };
    send(&mut socket, Message::Close(Some(close))).await;
}
