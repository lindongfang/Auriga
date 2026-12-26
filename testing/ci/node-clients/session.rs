//! 真实 HTTP 区间与恢复后的首条增量均在独立程序内核对，不用服务器计数替代。
use crate::access::{Device, Target};
use auriga_client::{
    Client,
    protocol::{
        AccessScope, ClientKind, CommandOutcome, CommandPayload, CommandResponse,
        EmptyCommandParams, ServerFrame, SessionCreateParams, SessionHistoryPageParams,
        SessionHistoryPageResult, SessionPromptParams, SubscriptionTarget, TimelineGeneration,
        WatchState, WatchTopic, sideband::DEFAULT_MAX_EPHEMERAL_BLOB_BYTES as MAX,
    },
    remote::access::AccessError,
};
use std::time::Duration;
use tokio::time::timeout;

const MIME: &str = "application/octet-stream";

fn blob_id(device: &Device) -> String {
    format!("{}-claim", device.id)
}

pub async fn withdrawn(d: &Device, t: &Target) {
    let response = d
        .blob(t)
        .download(&blob_id(d), Some("bytes=1-4"))
        .await
        .unwrap();
    assert!(response.status.as_u16() == 401 && response.body.is_empty());
}

pub async fn notifier_denied(d: &Device, t: &Target) {
    let blocked = d.blob(t).stage(&blob_id(d), MIME, vec![7; 32].into()).await;
    assert!(matches!(blocked, Err(AccessError::Http(code)) if code.as_u16() == 403));
    let response = d.blob(t).download(&blob_id(d), None).await.unwrap();
    assert!(response.status.as_u16() == 403 && response.body.is_empty());
}

async fn next(c: &mut Client) -> ServerFrame {
    timeout(Duration::from_secs(15), c.next())
        .await
        .expect("deadline")
        .expect("frame")
}

pub async fn read_status(c: &mut Client, t: &Target) {
    c.command(
        "check".into(),
        CommandPayload::HostStatus(EmptyCommandParams {}),
    )
    .await
    .unwrap();
    assert!(matches!(next(c).await, ServerFrame::CommandResult {
        request_id, outcome: CommandOutcome::Err {
            category: auriga_client::protocol::ContractErrorCategory::Unauthorized, ..
        }} if request_id == "check"));
    c.subscribe(
        "status".into(),
        SubscriptionTarget::Watch {
            topic: WatchTopic::HostStatus,
        },
    )
    .await
    .unwrap();
    assert!(matches!(next(c).await, ServerFrame::WatchUpdate {
        subscription_id, state: WatchState::HostStatus(status), ..
    } if subscription_id == "status" && status.node_id == t.node && status.remote_gateway_enabled));
    c.unsubscribe("status").await.unwrap();
}

async fn upload(d: &Device, t: &Target) -> (String, Vec<u8>) {
    let too_big = d
        .blob(t)
        .stage(&format!("{}-over", d.id), MIME, vec![0; MAX + 1].into())
        .await;
    assert!(matches!(too_big, Err(AccessError::TooLarge)));
    let max = d
        .blob(t)
        .stage(&format!("{}-limit", d.id), MIME, vec![42; MAX].into())
        .await
        .expect("16 MiB");
    assert_eq!(max.byte_len, MAX as u64);
    assert!(max.owner_client_id == format!("remote:{}", d.id) && max.is_ephemeral);
    let id = blob_id(d);
    let mut sample = b"\x89PNG\r\n\x1a\n".to_vec();
    sample.extend(0..=255);
    let staged = d
        .blob(t)
        .stage(&id, "image/png", sample.clone().into())
        .await
        .expect("stage");
    assert!(
        staged.blob_id == id
            && staged.owner_client_id == max.owner_client_id
            && staged.is_ephemeral
    );
    (id, sample)
}

async fn create(c: &mut Client, t: &Target) -> String {
    c.command(
        "create".into(),
        CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: t.workspace.clone(),
            harness_id: if t.next == "manual" { "agy" } else { "mock" }.into(),
            title: Some("NPKG external".into()),
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: Default::default(),
        }),
    )
    .await
    .unwrap();
    let ServerFrame::CommandResult {
        request_id,
        outcome:
            CommandOutcome::Ok {
                response: CommandResponse::SessionCreate(session),
            },
    } = next(c).await
    else {
        panic!("create rejected")
    };
    assert_eq!(request_id, "create");
    session.session_id
}

async fn check_range(d: &Device, t: &Target, id: &str, sample: &[u8]) {
    let part = d.blob(t).download(id, Some("bytes=12-43")).await.unwrap();
    assert_eq!(part.status.as_u16(), 206);
    assert_eq!(
        part.content_range,
        Some(format!("bytes 12-43/{}", sample.len()))
    );
    assert!(part.body == sample[12..44]);
}

// 仅保留合成对象和公开水位。原设备与会话标识留在同一外部进程内。
pub struct Sample {
    pub applied: u64,
    pub received: u64,
    sid: String,
    generation: TimelineGeneration,
    attachment: Vec<u8>,
}

impl Sample {
    pub async fn read_back(&self, d: &Device, t: &Target) -> SessionHistoryPageResult {
        let mut client = d.connect(t, ClientKind::RemoteSessionClient).await.unwrap();
        let welcome = client.welcome().expect("retained handshake");
        assert!(welcome.node_id == t.node && welcome.granted_scope == AccessScope::RemoteClient);
        read_status(&mut client, t).await;
        let params = SessionHistoryPageParams {
            session_id: self.sid.clone(),
            generation: Some(self.generation),
            subagent_session_id: None,
            direction: None,
            cursor_turn: None,
            turns_per_page: None,
            continuation: None,
            recovery_id: None,
            recovery_after_seq: None,
            target_seq: None,
            expanded_scopes: None,
        };
        client
            .command("page".into(), CommandPayload::SessionHistoryPage(params))
            .await
            .unwrap();
        let ServerFrame::CommandResult {
            request_id,
            outcome:
                CommandOutcome::Ok {
                    response: CommandResponse::SessionHistoryPage(page),
                },
        } = next(&mut client).await
        else {
            panic!("history rejected")
        };
        assert!(
            request_id == "page"
                && page.session_id == self.sid
                && page.generation == Some(self.generation)
                && !page.items.is_empty()
                && page.persisted_watermark_seq >= self.received
                && !page.has_write_gap
                && page.next_continuation.is_none()
                && page.next_cursor_turn.is_none()
        );
        check_range(d, t, &blob_id(d), &self.attachment).await;
        page
    }
}

pub async fn exercise(mut c: Client, d: &Device, t: &Target) -> (Client, Sample) {
    read_status(&mut c, t).await;
    let sid = create(&mut c, t).await;
    let (id, sample) = upload(d, t).await;
    c.subscribe(
        "timeline".into(),
        SubscriptionTarget::CursorStream {
            stream_id: sid.clone(),
            resume_cursor: None,
        },
    )
    .await
    .unwrap();
    c.subscribe(
        "summary".into(),
        SubscriptionTarget::Watch {
            topic: WatchTopic::SessionsSummary,
        },
    )
    .await
    .unwrap();
    loop {
        match next(&mut c).await {
            ServerFrame::WatchUpdate {
                subscription_id,
                state: WatchState::SessionsSummary(rows),
                ..
            } => {
                assert!(subscription_id == "summary" && rows.iter().any(|r| r.session_id == sid));
                break;
            }
            ServerFrame::StreamReset {
                subscription_id, ..
            } if subscription_id == "timeline" => {}
            _ => panic!("initial subscriptions"),
        }
    }
    c.command(
        "send".into(),
        CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.clone(),
            text: "NPKG external attachment".into(),
            attachment_blob_ids: vec![id.clone()],
            effort: None,
            turn_options: Default::default(),
        }),
    )
    .await
    .unwrap();
    let mut accepted = false;
    let mut applied = None;
    let mut terminal = None;
    while !accepted || terminal.is_none() {
        match next(&mut c).await {
            ServerFrame::WatchUpdate {
                subscription_id, ..
            } if subscription_id == "summary" => {}
            ServerFrame::CommandResult {
                request_id,
                outcome:
                    CommandOutcome::Ok {
                        response: CommandResponse::SessionPrompt(ack),
                    },
            } => {
                assert!(
                    !accepted
                        && request_id == "send"
                        && ack.session_id == sid
                        && !ack.run_id.is_empty()
                );
                accepted = true;
            }
            ServerFrame::StreamDelta {
                subscription_id,
                frame,
            } if subscription_id == "timeline" => {
                if frame.delta.item_key.ends_with(":turn_end") {
                    terminal = Some(frame.stamp);
                } else {
                    assert!(c.applied("timeline", frame.stamp));
                    applied = Some(frame.stamp);
                }
            }
            _ => panic!("prompt or stream"),
        }
    }
    let applied = applied.expect("applied");
    let received = terminal.expect("received");
    assert_eq!(applied.generation(), received.generation());
    assert!(applied.event_seq() < received.event_seq());
    check_range(d, t, &id, &sample).await;
    let fresh = d.connect(t, ClientKind::RemoteSessionClient).await.unwrap();
    let mut live = c.reconnect(fresh).await.unwrap();
    assert_eq!(live.sent_frames(), 2);
    let (mut watch, mut replay) = (false, false);
    while !(watch && replay) {
        match next(&mut live).await {
            ServerFrame::WatchUpdate {
                subscription_id,
                state: WatchState::SessionsSummary(rows),
                ..
            } => {
                assert!(
                    subscription_id == "summary" && rows.iter().any(|row| row.session_id == sid)
                );
                watch = true;
            }
            ServerFrame::StreamDelta {
                subscription_id,
                frame,
            } if subscription_id == "timeline" => {
                assert!(
                    !replay
                        && frame.stamp == received
                        && frame.delta.item_key.ends_with(":turn_end")
                );
                assert!(live.applied("timeline", frame.stamp));
                replay = true;
            }
            _ => panic!("unexpected reconnect frame"),
        }
    }
    assert_eq!(live.sent_frames(), 2);
    check_range(d, t, &id, &sample).await;
    (
        live,
        Sample {
            sid,
            generation: received.generation(),
            applied: applied.event_seq().get(),
            received: received.event_seq().get(),
            attachment: sample,
        },
    )
}
