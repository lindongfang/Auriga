//! 按夹具实测顺序逐个消费宿主事件。未知事件、越序和额外终态都必须可见。

use super::{Fixture, HarnessStreamEvent as Event, OpenedHarnessSession, event};
use auriga_protocol::TimelineItemKind;
use std::time::Duration;
use tokio::sync::mpsc::Receiver;
use tokio::time::timeout;

pub(super) async fn starts<F: Fixture>(session: &mut OpenedHarnessSession, turn: u8) {
    for expected in F::starts(turn) {
        assert!(
            matches!(event(session).await, Event::TurnStarted { native_turn_id } if native_turn_id == expected),
            "unexpected turn start"
        );
    }
}

fn root_chunk(event: &Event, expected: &str) -> bool {
    matches!(
        event,
        Event::Delta {
            background: false,
            kind: TimelineItemKind::AssistantMessage,
            subagent_session_id: None,
            is_complete: false,
            text_delta: Some(text),
            ..
        } if text == expected
    )
}

pub(super) async fn chunk(session: &mut OpenedHarnessSession, expected: &str) {
    assert!(
        root_chunk(&event(session).await, expected),
        "unexpected response chunk or event order"
    );
}

pub(super) async fn finish(session: &mut OpenedHarnessSession, expected: &str) {
    assert!(
        matches!(event(session).await, Event::TurnFinished { stop_reason } if stop_reason == expected),
        "unexpected terminal or event order"
    );
}

// 关闭句柄并释放最后一个引用后，等转发任务送完已经在途的事件。
pub(super) async fn drain(events: &mut Receiver<Event>) -> Result<(), &'static str> {
    timeout(Duration::from_secs(3), async {
        let mut extra = false;
        while events.recv().await.is_some() {
            extra = true;
        }
        if extra { Err("trailing event") } else { Ok(()) }
    })
    .await
    .map_err(|_| "event producer still running")?
}

#[cfg(test)]
mod tests {
    use super::*;
    use auriga_protocol::DeltaMergeMode;
    use tokio::sync::mpsc;

    fn delta(text: &str) -> Event {
        Event::Delta {
            background: false,
            display: None,
            item_key: "message".into(),
            subagent_session_id: None,
            kind: TimelineItemKind::AssistantMessage,
            is_complete: false,
            merge_mode: DeltaMergeMode::Append,
            text_delta: Some(text.into()),
        }
    }

    #[test]
    fn rejects_missing_middle_chunk() {
        let expected = super::super::Acp::reply(1, false);
        let last = delta(&expected[2]);
        assert!(root_chunk(&last, &expected[2]));
        assert!(!root_chunk(&last, &expected[1]));
    }

    async fn rejects_trailing(event: Event) {
        let (tx, mut rx) = mpsc::channel(1);
        let sender = tokio::spawn(async move {
            tokio::task::yield_now().await;
            assert!(tx.send(event).await.is_ok());
        });
        assert_eq!(drain(&mut rx).await, Err("trailing event"));
        sender.await.expect("late sender");
    }

    #[tokio::test]
    async fn rejects_duplicate_terminal() {
        rejects_trailing(Event::TurnFinished {
            stop_reason: "end_turn".into(),
        })
        .await;
    }

    #[tokio::test]
    async fn rejects_late_delta() {
        rejects_trailing(delta("late")).await;
    }
}
