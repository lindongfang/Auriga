use super::access::{DENIED, FORBIDDEN, Node, Result, now};
use crate::kernel::{
    events::{EventHub, ReplayCheck},
    store::Grant,
};
use auriga_protocol::NodeCursor;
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
    #[serde(rename = "events.subscribe")]
    Subscribe { cursor: Option<Cursor> },
    #[serde(rename = "events.view")]
    View { session_id: Option<String> },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cursor {
    node_boot_id: String,
    node_sequence: u64,
}

pub(super) fn cursor_json(cursor: &NodeCursor) -> serde_json::Value {
    json!({"node_boot_id":cursor.node_boot_id,"node_sequence":cursor.node_sequence})
}

fn batch(events: &EventHub, from: Option<NodeCursor>) -> (NodeCursor, Message) {
    let mut end = events.cursor();
    let mut data = json!({"type":"RESET_REQUIRED"});
    if let Some(from) = from {
        let replay = events.replay_since(&from);
        let (items, gap) = match replay {
            ReplayCheck::Resume { missed_events } => (Some(missed_events), false),
            ReplayCheck::ResumeControlOnly {
                missed_control_events,
                ..
            } => (Some(missed_control_events), true),
            ReplayCheck::ResetRequired { reason, .. } => {
                data["reason"] = json!(format!("{reason:?}"));
                (None, false)
            }
        };
        if let Some(items) = items {
            let mut frames = Vec::new();
            let mut bytes = 0;
            for item in items {
                if bytes >= 256 * 1024 {
                    end = item.cursor;
                    end.node_sequence -= 1;
                    break;
                }
                bytes += item.payload.len();
                let payload = serde_json::from_str::<serde_json::Value>(&item.payload)
                    .expect("internal event JSON");
                frames.push(json!({"cursor":cursor_json(&item.cursor), "data":payload}));
            }
            data = json!({"type":"events","events":frames,"history_required":gap});
        }
    }
    data["cursor"] = cursor_json(&end);
    (end, Message::Text(data.to_string().into()))
}

async fn renew(node: &Node, access_token: String, grant: &mut Grant) -> Result<()> {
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
    let Ok(mut updates) = node.run(|a| Ok(a.db.updates())).await else {
        return;
    };
    let viewer = super::direct::viewer(node.clone());
    let mut subscribed = false;
    let mut cursor = None;
    let mut flush = interval(Duration::from_millis(32));
    flush.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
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
                    let token = match serde_json::from_str::<ClientFrame>(&text) {
                        Ok(ClientFrame::Subscribe{cursor:from}) if !subscribed => {
                            subscribed = true;
                            cursor = from.map(|c| NodeCursor{node_boot_id:c.node_boot_id,node_sequence:c.node_sequence});
                            updates.mark_changed();
                            continue;
                        }
                        Ok(ClientFrame::View{session_id}) if subscribed => {
                            viewer.send_replace(session_id);
                            continue;
                        }
                        Ok(ClientFrame::Renew{access_token}) => access_token,
                        _ => break 4001,
                    };
                    if renew(&node, token, &mut grant).await.is_err() {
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
            },
            _ = flush.tick(), if subscribed => {
                if !updates.has_changed().unwrap_or(false) { continue; }
                updates.borrow_and_update();
                let device = grant.device_id.clone();
                let Ok((end, frame, more)) = node.run(move |a| {
                    if !a.db.active(&device,now())? { return Err(DENIED); }
                    let events = a.db.events();
                    let (end, frame) = batch(events, cursor);
                    let more = end != events.cursor();
                    Ok((end, frame, more))
                }).await else { break 4003 };
                if !send(&mut socket,frame).await { return; }
                cursor = Some(end);
                if more { updates.mark_changed(); }
            }
        }
    };
    let close = CloseFrame {
        code,
        reason: Default::default(),
    };
    send(&mut socket, Message::Close(Some(close))).await;
}
