//! NPKG-007。只读订阅两个合成会话。外层须将各步与同一原生回合、取消实收和放行顺序对齐。
use crate::{access::Target, signal};
use auriga_client::{
    Client,
    protocol::{
        CursorStreamFrame, ServerFrame, SessionSummary, SubscriptionTarget, TimelineDelta,
        TimelineGeneration, TimelineItemKind, WatchState, WatchTopic,
    },
};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use std::{path::Path, time::Duration};

fn digest(token: &str) -> String {
    format!("{:x}", Sha256::digest(serde_json::to_vec(token).unwrap()))
}

fn plain(path: &str) -> &Path {
    Path::new(path.strip_prefix(r"\\?\").unwrap_or(path))
}

struct Turn {
    id: String,
    generation: TimelineGeneration,
    label: &'static str,
    turn: Option<u32>,
    seq: u64,
    steps: usize,
    running: bool,
    ended: bool,
}

impl Turn {
    fn new(row: &SessionSummary, label: &'static str) -> Self {
        assert!(row.is_running && !row.session_id.is_empty());
        Self {
            id: row.session_id.clone(),
            generation: row.generation,
            label,
            turn: None,
            seq: 0,
            steps: 0,
            running: true,
            ended: false,
        }
    }

    fn update(&mut self, row: &SessionSummary) {
        assert!(row.session_id == self.id && row.generation == self.generation);
        assert!(self.running || !row.is_running, "unexpected new run");
        self.running = row.is_running;
    }

    fn apply(&mut self, frame: &CursorStreamFrame<TimelineDelta>) {
        let d = &frame.delta;
        let seq = frame.stamp.event_seq().get();
        assert!(!self.ended && frame.stream_id == self.id);
        assert!(frame.stamp.generation() == self.generation && d.subagent_session_id.is_none());
        assert!(seq > self.seq && (seq == self.seq + 1 || frame.coalesced));
        self.seq = seq;
        let text = d.text_delta.as_deref().unwrap_or_default();
        if self.turn.is_none() {
            assert!(seq == 1 && d.kind == TimelineItemKind::UserPrompt);
            assert!(text == format!("npkg-{}", self.label));
            self.turn = Some(d.turn_index);
            return;
        }
        assert!(self.turn == Some(d.turn_index) && d.kind == TimelineItemKind::AssistantMessage);
        if d.item_key == format!("t{}:turn_end", d.turn_index) {
            // 两种原因经过出口合帧都可能是空文本。只将新锚点算作本回合终态。
            assert!(frame.stamp.anchor_seq().get() == seq && !frame.coalesced);
            assert!(d.is_complete && text.is_empty());
            assert!(self.steps == if self.label == "codex-a" { 3 } else { 4 });
            self.ended = true;
            return;
        }
        assert!(!d.is_complete && !text.trim().is_empty());
        for part in text.split_ascii_whitespace() {
            let stage = ["started", "closed", "reopened", "sibling-cancelled"][self.steps];
            assert!(part == format!("{}-{stage}", self.label));
            self.steps += 1;
        }
        assert!(seq == 1 + self.steps as u64);
    }

    fn receipt(&self) -> Value {
        assert!(self.ended && !self.running);
        json!({
            "rootSession": digest(&self.id),
            "generation": digest(&self.generation.encode_token()),
            "primaryTurn": self.turn.unwrap(),
            "primaryEndSeq": self.seq,
        })
    }
}

fn rows<'a>(all: &'a [SessionSummary], root: &Path) -> [&'a SessionSummary; 2] {
    assert!(all.len() == 2);
    [("NpkgFirst", "workspace"), ("NpkgSecond", "workspace-b")].map(|(title, dir)| {
        let row = all
            .iter()
            .find(|s| s.title.as_deref() == Some(title))
            .expect("test session");
        assert!(row.harness_id == "codex" && !row.archived && !row.is_worktree);
        assert!(plain(&row.workspace_path) == root.join(dir));
        assert!(row.queued_inputs == 0 && row.pending_approvals == 0);
        row
    })
}

async fn read(client: &mut Client) -> ServerFrame {
    tokio::time::timeout(Duration::from_secs(25), client.next())
        .await
        .expect("shared deadline")
        .expect("shared frame")
}

pub async fn observe(client: &mut Client, target: &Target) {
    let root = plain(&target.workspace);
    assert!(root.is_absolute());
    client
        .subscribe(
            "sessions".into(),
            SubscriptionTarget::Watch {
                topic: WatchTopic::SessionsSummary,
            },
        )
        .await
        .unwrap();
    let ServerFrame::WatchUpdate {
        subscription_id,
        state: WatchState::SessionsSummary(snapshot),
        ..
    } = read(client).await
    else {
        panic!("initial summary")
    };
    assert!(subscription_id == "sessions");
    let [one, two] = rows(&snapshot, root);
    let mut a = Turn::new(one, "codex-a");
    let mut b = Turn::new(two, "codex-b");
    assert!(a.id != b.id && a.generation != b.generation);
    for turn in [&a, &b] {
        client
            .subscribe(
                turn.label.into(),
                SubscriptionTarget::CursorStream {
                    stream_id: turn.id.clone(),
                    resume_cursor: None,
                },
            )
            .await
            .unwrap();
    }
    let mut stage = 0;
    loop {
        match read(client).await {
            ServerFrame::WatchUpdate {
                subscription_id,
                state: WatchState::SessionsSummary(snapshot),
                ..
            } => {
                assert!(subscription_id == "sessions");
                let [one, two] = rows(&snapshot, root);
                a.update(one);
                b.update(two);
                assert!((stage >= 1 || a.running) && (stage >= 3 || b.running));
            }
            ServerFrame::StreamDelta {
                subscription_id,
                frame,
            } => {
                match subscription_id.as_str() {
                    "codex-a" if stage < 2 => {
                        a.apply(&frame);
                        assert!(a.steps <= 3 && (!a.ended || stage == 1));
                    }
                    "codex-b" => {
                        b.apply(&frame);
                        assert!((b.steps < 4 || stage >= 2) && (!b.ended || stage == 3));
                    }
                    _ => panic!("unexpected turn"),
                }
                assert!(client.applied(&subscription_id, frame.stamp));
            }
            _ => panic!("unexpected frame, missing history or changed generation"),
        }
        match stage {
            0 if a.steps == 3 && b.steps == 3 => {
                signal("shared-ready");
                stage = 1;
            }
            1 if a.ended && !a.running && b.running => {
                signal("shared-first");
                stage = 2;
            }
            2 if b.steps == 4 && b.running => {
                signal("shared-progress");
                stage = 3;
            }
            3 if b.ended && !b.running => {
                signal(&json!({"first":a.receipt(),"second":b.receipt()}).to_string());
                return;
            }
            _ => {}
        }
    }
}
