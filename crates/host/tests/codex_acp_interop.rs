//! ACP interop through the real host session pump and a managed stdio peer.

mod support;

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use auriga_contract::{
    ApprovalCardPayload, ApprovalCardStatus, ClientFrame, CommandPayload, CommandResponse,
    ContractErrorCategory, CursorStreamFrame, PermissionDecisionInput, ServerFrame,
    SessionCancelParams, SessionCreateParams, SessionPromptParams, TimelineDelta, TimelineItemKind,
};
use auriga_control_plane::ports::control_store::{ApprovalAuditDecision, ControlStore};
use auriga_host::logging::{RotatingLogConfig, RotatingLogWriter};
use auriga_host::{HeadlessHost, HeadlessHostConfig};
use auriga_platform::HostPaths;
use support::{InProcessProtocolClient, TempTestDir, mock_harness_registry, read_mock_counters};

type Delta = CursorStreamFrame<TimelineDelta>;
const SUBSCRIPTION: &str = "interop-cursor";
const WAIT: Duration = Duration::from_secs(8);
const QUIET: Duration = Duration::from_millis(100);

struct Fixture {
    host: HeadlessHost,
    client: InProcessProtocolClient,
    session_id: String,
    tmp: TempTestDir,
    last_seq: u64,
    logged_stops: usize,
    _log_subscriber: tracing::subscriber::DefaultGuard,
}

impl Fixture {
    async fn open(mode: &str, request_timeout: Duration) -> Self {
        Self::open_harness(mode, request_timeout, "mock").await
    }

    async fn open_harness(mode: &str, request_timeout: Duration, harness_id: &str) -> Self {
        let tmp = TempTestDir::new("acp-interop");
        let workspace = tmp.sub("workspace");
        std::fs::create_dir_all(&workspace).expect("create workspace");
        let subscriber = tracing_subscriber::fmt()
            .with_writer(RotatingLogWriter::new(
                RotatingLogConfig::for_dir(tmp.sub("logs")),
                false,
            ))
            .with_ansi(false)
            .with_max_level(tracing::Level::DEBUG)
            .finish();
        let log_subscriber = tracing::subscriber::set_default(subscriber);
        let paths = HostPaths::from_data_dir(tmp.sub("data"), tmp.sub("logs"))
            .expect("isolated host paths");
        let env = BTreeMap::from([
            (mode.to_owned(), "1".to_owned()),
            (
                "AURIGA_MOCK_ACP_GATE_DIR".to_owned(),
                tmp.path.to_string_lossy().into_owned(),
            ),
            (
                "AURIGA_MOCK_COUNTERS_FILE".to_owned(),
                tmp.sub("counters").to_string_lossy().into_owned(),
            ),
        ]);
        let mut config = HeadlessHostConfig::for_paths(paths);
        config.keyvault_prefer_hardware = false;
        config.harness_registry = mock_harness_registry(env);
        if harness_id != "mock" {
            let mock = config
                .harness_registry
                .get("mock")
                .expect("mock command")
                .clone();
            config.harness_registry.register(harness_id, mock);
        }
        config.harness_request_timeout = request_timeout;
        let host = HeadlessHost::start(config).expect("start host");
        let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
        let CommandResponse::SessionCreate(created) = client
            .send_command(CommandPayload::SessionCreate(SessionCreateParams {
                workspace_path: workspace.to_string_lossy().into_owned(),
                harness_id: harness_id.to_owned(),
                title: None,
            }))
            .await
            .expect("create session through host")
        else {
            panic!("expected SessionCreate response");
        };
        let session_id = created.session_id;
        assert!(
            client
                .subscribe_cursor(SUBSCRIPTION, &session_id, None)
                .await
                .is_none()
        );
        Self {
            host,
            client,
            session_id,
            tmp,
            last_seq: 0,
            logged_stops: 0,
            _log_subscriber: log_subscriber,
        }
    }

    async fn v2() -> Self {
        Self::open("AURIGA_MOCK_ACP_V2", Duration::from_secs(4)).await
    }

    async fn prompt(&mut self, text: &str) {
        let command = CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: self.session_id.clone(),
            text: text.to_owned(),
            attachment_blob_ids: Vec::new(),
        });
        self.client
            .send_command(command)
            .await
            .expect("submit prompt");
    }

    async fn cancel(&mut self) {
        self.client
            .send_command(CommandPayload::SessionCancel(SessionCancelParams {
                session_id: self.session_id.clone(),
            }))
            .await
            .expect("cancel prompt");
    }

    async fn expect_pending_approval(&mut self, tool_call_id: &str) -> ApprovalCardPayload {
        let deadline = Instant::now() + WAIT;
        loop {
            let delta = self.delta(deadline).await.delta;
            assert!(!terminal(&delta), "terminal before approval: {delta:?}");
            if let Some(card) = delta.approval_card {
                assert_eq!(card.tool_call_id, tool_call_id);
                assert_eq!(card.status, ApprovalCardStatus::Pending);
                return card;
            }
        }
    }

    async fn expect_adjacent_child_activity(&mut self, delegation_id: &str) {
        let deadline = Instant::now() + WAIT;
        let mut delegation_seq = None;
        let mut approved = false;
        let mut saw_child_text = false;
        loop {
            let frame = self.delta(deadline).await;
            let seq = frame.stamp.event_seq().get();
            let delta = frame.delta;
            assert!(!terminal(&delta), "unexpected startup terminal: {delta:?}");
            if let Some(delegation) = &delta.delegation {
                assert_eq!(delegation.delegation_id, delegation_id);
                assert_eq!(delegation.subagent_session_id, "startup-child");
                assert_eq!(delegation.parent_session_id, self.session_id);
                assert!(delta.subagent_session_id.is_none());
                assert!(
                    delegation_seq.replace(seq).is_none(),
                    "duplicate delegation"
                );
            }
            if let Some(card) = &delta.approval_card {
                assert!(
                    delegation_seq.is_some_and(|delegated| delegated < seq),
                    "child approval at {seq} must follow delegation, got {delegation_seq:?}"
                );
                assert_eq!(card.tool_call_id, "startup-child-tool");
                assert_eq!(card.subagent_session_id.as_deref(), Some("startup-child"));
                assert_eq!(delta.subagent_session_id.as_deref(), Some("startup-child"));
                if card.status == ApprovalCardStatus::Pending {
                    assert!(!approved);
                    self.approve(&card.approval_id).await;
                    approved = true;
                }
            }
            if delta.kind == TimelineItemKind::AssistantMessage {
                match delta.text_delta.as_deref() {
                    Some("child-selected-on-wire") => {
                        assert_eq!(delta.subagent_session_id.as_deref(), Some("startup-child"));
                        saw_child_text = true;
                    }
                    Some("root-after-child-selection") => {
                        assert!(delta.subagent_session_id.is_none());
                        break;
                    }
                    _ => panic!("unexpected startup message: {delta:?}"),
                }
            }
        }
        assert!(approved && saw_child_text, "missing startup child activity");
    }

    async fn expect_standard_child_terminal(&mut self) {
        let deadline = Instant::now() + WAIT;
        let mut completed = false;
        loop {
            let delta = self.delta(deadline).await.delta;
            if let Some(delegation) = delta.delegation {
                assert_eq!(delegation.delegation_id, "acp-subagent:startup-child");
                assert_eq!(
                    delegation.status,
                    auriga_contract::SubagentStatus::Completed
                );
                assert_eq!(delegation.title, "Startup child");
                completed = true;
            }
            if delta.item_key.ends_with(":turn_end") {
                assert!(
                    completed,
                    "child state must be published before its terminal"
                );
                assert_eq!(delta.subagent_session_id.as_deref(), Some("startup-child"));
                break;
            }
        }
    }

    async fn approve(&mut self, approval_id: &str) {
        let decision = self
            .client
            .approval_decide(
                &self.session_id,
                approval_id,
                PermissionDecisionInput::Selected {
                    option_id: "second-option".to_owned(),
                },
            )
            .await
            .expect("commit approval");
        assert!(decision.applied);
    }

    fn release(&self, gate: &str) {
        std::fs::write(self.tmp.sub(gate), []).expect("release mock frame gate");
    }

    fn native_id(&self) -> String {
        self.host
            .control_store()
            .get_session(&self.session_id)
            .expect("read session row")
            .expect("session row")
            .native_session_id
            .expect("native session ID")
    }

    async fn next_delta(&mut self, deadline: Instant) -> Option<Delta> {
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let frame = self.client.next_frame(remaining).await?;
            if let ServerFrame::StreamDelta {
                subscription_id,
                frame,
            } = frame
            {
                assert_eq!(subscription_id, SUBSCRIPTION);
                assert_eq!(frame.stream_id, self.session_id);
                let seq = frame.stamp.event_seq().get();
                assert!(
                    seq > self.last_seq,
                    "stream sequence did not increase: {frame:?}"
                );
                self.last_seq = seq;
                return Some(frame);
            }
        }
    }

    async fn delta(&mut self, deadline: Instant) -> Delta {
        self.next_delta(deadline)
            .await
            .expect("expected stream delta before deadline")
    }

    async fn expect_text(&mut self, expected: &[&str]) -> u32 {
        let deadline = Instant::now() + WAIT;
        let mut turn = None;
        // 订阅端可以合并同一消息的相邻增量，文本顺序与归属须保持。
        let expected = expected.concat();
        let mut remaining = expected.as_str();
        while !remaining.is_empty() {
            let delta = self.delta(deadline).await.delta;
            assert!(
                !terminal(&delta),
                "terminal before text {remaining}: {delta:?}"
            );
            if delta.kind == TimelineItemKind::AssistantMessage {
                let text = delta
                    .text_delta
                    .as_deref()
                    .filter(|text| !text.is_empty())
                    .expect("expected a nonempty assistant text delta");
                remaining = remaining.strip_prefix(text).unwrap_or_else(|| {
                    panic!("unexpected assistant text {text:?}; remaining {remaining:?}")
                });
                assert!(
                    delta.item_key.ends_with(":mock-assistant-message"),
                    "agent source was lost: {delta:?}"
                );
                assert_eq!(delta.turn_index, *turn.get_or_insert(delta.turn_index));
            }
        }
        turn.expect("nonempty expected assistant text")
    }

    async fn expect_terminal(&mut self, expected_error: Option<&str>) -> Delta {
        let deadline = Instant::now() + WAIT;
        loop {
            let frame = self.delta(deadline).await;
            let delta = &frame.delta;
            if terminal(delta) {
                assert!(delta.is_complete);
                if let Some(reason) = expected_error {
                    assert!(
                        delta.item_key.ends_with(":error"),
                        "expected failure: {delta:?}"
                    );
                    assert!(
                        delta
                            .text_delta
                            .as_deref()
                            .is_some_and(|text| text.contains(reason)),
                        "wrong failure: {delta:?}"
                    );
                } else {
                    assert!(
                        delta.item_key.ends_with(":turn_end"),
                        "expected turn end: {delta:?}"
                    );
                    assert!(delta.text_delta.as_deref().unwrap_or_default().is_empty());
                }
                return frame;
            }
            assert_ne!(
                delta.kind,
                TimelineItemKind::AssistantMessage,
                "unexpected assistant text: {delta:?}"
            );
        }
    }

    fn expect_stop_reason(&mut self, expected: &str) {
        let log =
            std::fs::read_to_string(self.tmp.sub("logs").join("auriga.log")).expect("ACP log");
        let mut stops = log
            .lines()
            .filter(|line| {
                line.split_ascii_whitespace()
                    .any(|word| word == "acp_turn_finished")
            })
            .skip(self.logged_stops);
        let reason = stops
            .next()
            .and_then(|line| {
                line.split_ascii_whitespace()
                    .find_map(|word| word.strip_prefix("stop_reason="))
            })
            .map(|reason| reason.trim_matches('"'));
        assert_eq!(reason, Some(expected));
        assert!(
            stops.next().is_none(),
            "multiple ACP stop diagnostics in one turn"
        );
        self.logged_stops += 1;
    }

    async fn quiet(&mut self) {
        let deadline = Instant::now() + QUIET;
        while let Some(frame) = self.next_delta(deadline).await {
            assert!(!terminal(&frame.delta), "unexpected terminal: {frame:?}");
            assert_ne!(
                frame.delta.kind,
                TimelineItemKind::AssistantMessage,
                "unexpected assistant text: {frame:?}"
            );
            assert!(
                frame.delta.approval_card.is_none(),
                "unexpected approval transition: {frame:?}"
            );
        }
    }

    async fn stop(self) {
        drop(self.client);
        self.host.shutdown().await;
    }
}

fn terminal(delta: &TimelineDelta) -> bool {
    delta.item_key.ends_with(":turn_end") || delta.item_key.ends_with(":error")
}

#[tokio::test]
async fn acp_013_014_correlates_root_activity_in_both_ack_orders() {
    let mut f = Fixture::v2().await;

    f.prompt("ack-first").await;
    let first = f
        .expect_text(&["assistant-part-1", "assistant-part-2"])
        .await;
    f.quiet().await;
    f.release("finish-ack-first");
    let end = f.expect_terminal(None).await.delta;
    assert_eq!(end.turn_index, first);
    f.expect_stop_reason("end_turn");
    f.quiet().await;

    f.prompt("late-ack").await;
    let second = f
        .expect_text(&[
            "assistant-part-1",
            "assistant-part-2",
            "terminal-before-ack",
        ])
        .await;
    assert!(second > first);
    f.quiet().await;
    f.release("release-late-ack");
    let end = f.expect_terminal(None).await.delta;
    assert_eq!(end.turn_index, second);
    f.expect_stop_reason("end_turn");
    f.quiet().await;

    f.prompt("autonomous").await;
    let third = f.expect_text(&["autonomous-observed"]).await;
    assert!(third > second);
    f.quiet().await;
    f.release("autonomous-release");
    assert_eq!(
        f.expect_text(&["assistant-part-1", "assistant-part-2"])
            .await,
        third
    );
    let end = f.expect_terminal(None).await.delta;
    assert_eq!(end.turn_index, third);
    f.expect_stop_reason("end_turn");
    f.quiet().await;
    f.stop().await;
}

#[tokio::test]
async fn acp_int_01_submits_prompt_with_forwardable_background_backlog() {
    let mut f = Fixture::open("AURIGA_MOCK_ACP_V2_PROMPT_BACKLOG", Duration::from_secs(4)).await;
    tokio::time::timeout(WAIT, f.prompt("prompt-through-background-backlog"))
        .await
        .expect("background events must not block prompt submission");

    let deadline = Instant::now() + WAIT;
    loop {
        let delta = f.delta(deadline).await.delta;
        assert!(
            !terminal(&delta),
            "terminal before background output: {delta:?}"
        );
        assert_ne!(delta.kind, TimelineItemKind::AssistantMessage);
        if delta.kind == TimelineItemKind::ReasoningBlock {
            assert!(delta.item_key.ends_with(":old-background-thought"));
            assert_eq!(delta.text_delta.as_deref(), Some("background reasoning"));
            break;
        }
    }
    let turn = f
        .expect_text(&["assistant-part-1", "assistant-part-2"])
        .await;
    assert_eq!(f.expect_terminal(None).await.delta.turn_index, turn);
    f.expect_stop_reason("end_turn");
    f.quiet().await;
    f.stop().await;
}

#[tokio::test]
async fn acp_int_02_autonomous_cancel_cannot_finish_the_next_local_turn() {
    const NEXT_PROMPT: &str = "prompt-after-autonomous-cancel";

    let mut f = Fixture::v2().await;
    f.prompt("start-autonomous-after-turn").await;
    let first = f
        .expect_text(&["assistant-part-1", "assistant-part-2"])
        .await;
    assert_eq!(f.expect_terminal(None).await.delta.turn_index, first);
    f.expect_stop_reason("end_turn");

    f.release("start-autonomous-after-turn");
    f.expect_text(&["autonomous-started"]).await;
    f.cancel().await;

    f.client
        .send_raw(ClientFrame::Command {
            request_id: NEXT_PROMPT.to_owned(),
            command: CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: f.session_id.clone(),
                text: NEXT_PROMPT.to_owned(),
                attachment_blob_ids: Vec::new(),
            }),
        })
        .await;
    let deadline = Instant::now() + WAIT;
    let next = loop {
        let delta = f.delta(deadline).await.delta;
        assert!(!terminal(&delta), "unexpected old terminal: {delta:?}");
        if delta.kind == TimelineItemKind::UserPrompt {
            assert_eq!(delta.text_delta.as_deref(), Some(NEXT_PROMPT));
            break delta.turn_index;
        }
    };
    assert!(next > first);
    f.release("finish-autonomous-cancel");

    assert_eq!(
        f.expect_text(&["assistant-part-1", "assistant-part-2"])
            .await,
        next
    );
    assert_eq!(f.expect_terminal(None).await.delta.turn_index, next);
    f.expect_stop_reason("end_turn");
    f.quiet().await;
    assert_eq!(
        read_mock_counters(&f.tmp.sub("counters")),
        [
            "initialize",
            "session_new",
            "session_prompt",
            "session_cancel_autonomous",
            "session_prompt"
        ]
    );
    f.stop().await;
}

#[tokio::test]
async fn acp_int_02_resolves_autonomous_approval_while_the_next_local_prompt_is_deferred() {
    let mut f = Fixture::v2().await;
    f.prompt("start-autonomous-approval").await;
    let first = f
        .expect_text(&["assistant-part-1", "assistant-part-2"])
        .await;
    assert_eq!(f.expect_terminal(None).await.delta.turn_index, first);
    f.expect_stop_reason("end_turn");

    f.release("start-autonomous-approval");
    let pending = f.expect_pending_approval("autonomous-write-tool").await;
    f.prompt("prompt-after-autonomous-approval").await;
    f.approve(&pending.approval_id).await;
    f.expect_text(&["autonomous-selected-on-wire"]).await;
    f.release("finish-autonomous-approval");

    let next = f
        .expect_text(&["assistant-part-1", "assistant-part-2"])
        .await;
    assert!(next > first);
    assert_eq!(f.expect_terminal(None).await.delta.turn_index, next);
    f.expect_stop_reason("end_turn");
    f.quiet().await;
    f.stop().await;
}

#[tokio::test]
async fn acp_int_02_owner_cancel_abandons_the_deferred_prompt_until_autonomous_idle() {
    let mut f = Fixture::v2().await;
    f.prompt("start-autonomous-deferred-cancel").await;
    let first = f
        .expect_text(&["assistant-part-1", "assistant-part-2"])
        .await;
    assert_eq!(f.expect_terminal(None).await.delta.turn_index, first);
    f.expect_stop_reason("end_turn");

    f.release("start-autonomous-deferred-cancel");
    f.expect_text(&["autonomous-started"]).await;
    f.prompt("cancelled-deferred-prompt").await;
    f.cancel().await;
    f.expect_text(&["autonomous-cancel-on-wire"]).await;
    f.quiet().await;
    f.release("finish-autonomous-deferred-cancel");

    let end = f.expect_terminal(None).await.delta;
    assert!(end.turn_index > first);
    assert_eq!(end.text_delta.as_deref(), Some(""));
    f.expect_stop_reason("cancelled");
    f.quiet().await;

    f.prompt("recovered-after-deferred-cancel").await;
    let recovered = f
        .expect_text(&["assistant-part-1", "assistant-part-2"])
        .await;
    assert!(recovered > end.turn_index);
    assert_eq!(f.expect_terminal(None).await.delta.turn_index, recovered);
    f.expect_stop_reason("end_turn");
    f.quiet().await;
    assert_eq!(
        read_mock_counters(&f.tmp.sub("counters")),
        [
            "initialize",
            "session_new",
            "session_prompt",
            "session_cancel_autonomous",
            "session_prompt"
        ]
    );
    f.stop().await;
}

#[tokio::test]
async fn acp_int_03_routes_root_permission_adjacent_to_session_new_reply() {
    let mut f = Fixture::open(
        "AURIGA_MOCK_ACP_V2_ADJACENT_PERMISSION",
        Duration::from_secs(4),
    )
    .await;
    f.prompt("finish-after-new-permission").await;
    let pending = f.expect_pending_approval("new-root-tool").await;
    f.approve(&pending.approval_id).await;
    let turn = f
        .expect_text(&[
            "new-permission-selected-on-wire",
            "assistant-part-1",
            "assistant-part-2",
        ])
        .await;
    assert_eq!(f.expect_terminal(None).await.delta.turn_index, turn);
    f.expect_stop_reason("end_turn");
    f.quiet().await;
    f.stop().await;
}

#[tokio::test]
async fn acp_int_03_routes_delegated_permission_in_the_session_new_batch() {
    for (mode, harness_id, delegation_id) in [
        (
            "AURIGA_MOCK_ACP_V1_ADJACENT_CHILD",
            "mock",
            "startup-delegation",
        ),
        (
            "AURIGA_MOCK_ACP_V2_ADJACENT_CHILD",
            "codex",
            "acp-subagent:startup-child",
        ),
    ] {
        let mut f = Fixture::open_harness(mode, Duration::from_secs(4), harness_id).await;
        f.prompt("delegated-child-activity").await;
        f.expect_adjacent_child_activity(delegation_id).await;
        if harness_id == "codex" {
            f.expect_standard_child_terminal().await;
            let turn = f
                .expect_text(&["assistant-part-1", "assistant-part-2"])
                .await;
            assert_eq!(f.expect_terminal(None).await.delta.turn_index, turn);
            f.expect_stop_reason("end_turn");
        } else {
            f.expect_terminal(None).await;
        }
        f.quiet().await;
        f.stop().await;
    }
}

#[tokio::test]
async fn acp_int_03_cancels_unowned_permissions_on_wire_without_a_root_card() {
    let mut f = Fixture::open_harness("AURIGA_MOCK_ACP_V2", Duration::from_secs(4), "codex").await;
    f.prompt("foreign-permission").await;
    let deadline = Instant::now() + WAIT;
    let mut text = String::new();
    loop {
        let delta = f.delta(deadline).await.delta;
        assert!(
            delta.approval_card.is_none(),
            "unowned approval reached the root: {delta:?}"
        );
        assert!(
            delta.delegation.is_none(),
            "foreign delegation reached the root: {delta:?}"
        );
        if terminal(&delta) {
            assert!(
                delta.item_key.ends_with(":turn_end"),
                "expected root terminal: {delta:?}"
            );
            break;
        }
        if delta.kind == TimelineItemKind::AssistantMessage {
            assert!(delta.subagent_session_id.is_none());
            text.push_str(delta.text_delta.as_deref().expect("assistant text"));
        }
    }
    assert_eq!(
        text,
        "child-cancelled-on-wireassistant-part-1assistant-part-2"
    );
    f.expect_stop_reason("end_turn");
    f.quiet().await;
    f.stop().await;
}

#[tokio::test]
async fn acp_int_04_peer_cancelled_on_wire_rejects_stale_local_selection() {
    let mut f = Fixture::v2().await;
    f.prompt("approval-cancel-wins").await;
    let deadline = Instant::now() + WAIT;
    let pending = loop {
        let delta = f.delta(deadline).await.delta;
        assert!(!terminal(&delta));
        if let Some(card) = delta.approval_card {
            assert_eq!(card.status, ApprovalCardStatus::Pending);
            break card;
        }
    };
    f.release("cancel-approval");
    let mut cancelled = false;
    loop {
        let delta = f.delta(deadline).await.delta;
        assert!(!terminal(&delta));
        if let Some(card) = delta.approval_card {
            assert_eq!(card.approval_id, pending.approval_id);
            assert_eq!(card.status, ApprovalCardStatus::Cancelled);
            assert_eq!(card.selected_option_id, None);
            assert!(!cancelled, "duplicate cancellation card");
            cancelled = true;
        } else if delta.kind == TimelineItemKind::AssistantMessage {
            assert_eq!(delta.text_delta.as_deref(), Some("first-cancelled-on-wire"));
            break;
        }
    }
    let result = f
        .client
        .approval_decide(
            &f.session_id,
            &pending.approval_id,
            PermissionDecisionInput::Selected {
                option_id: "second-option".to_owned(),
            },
        )
        .await;
    match result {
        Ok(result) => assert!(
            !result.applied,
            "wire-cancelled selection was reported applied"
        ),
        Err((category, _)) => assert_eq!(category, ContractErrorCategory::InvalidRequest),
    }
    if !cancelled {
        let delta = f.delta(deadline).await.delta;
        let card = delta.approval_card.expect("cancelled approval card");
        assert_eq!(card.approval_id, pending.approval_id);
        assert_eq!(card.status, ApprovalCardStatus::Cancelled);
        assert_eq!(card.selected_option_id, None);
    }
    assert!(
        f.host
            .control_store()
            .list_approval_audits(&f.session_id)
            .expect("approval audit rows")
            .iter()
            .all(|row| row.decision != ApprovalAuditDecision::Selected)
    );
    f.quiet().await;
    f.release("finish-approval-cancel-wins");
    f.expect_text(&["assistant-part-1", "assistant-part-2"])
        .await;
    f.expect_terminal(None).await;
    f.quiet().await;
    f.stop().await;
}

#[tokio::test]
async fn acp_015_cancels_only_the_requested_approval() {
    let mut f = Fixture::v2().await;
    f.prompt("approval-pair").await;
    let deadline = Instant::now() + WAIT;
    let mut cards = BTreeMap::new();
    while cards.len() < 2 {
        let delta = f.delta(deadline).await.delta;
        assert!(!terminal(&delta));
        if let Some(card) = delta.approval_card {
            assert_eq!(card.status, ApprovalCardStatus::Pending);
            assert_eq!(card.tool_name, "write_file");
            assert_eq!(
                card.options
                    .iter()
                    .map(|o| o.option_id.as_str())
                    .collect::<Vec<_>>(),
                ["reject", "second-option"]
            );
            assert!(cards.insert(card.tool_call_id.clone(), card).is_none());
        }
    }
    let first = &cards["first-tool"];
    let second = &cards["second-tool"];
    assert_ne!(first.approval_id, second.approval_id);
    f.release("cancel-approval");

    let mut cancelled = false;
    let mut wire_confirmed = false;
    let deadline = Instant::now() + WAIT;
    while !cancelled || !wire_confirmed {
        let delta = f.delta(deadline).await.delta;
        assert!(!terminal(&delta));
        if let Some(ApprovalCardPayload {
            approval_id,
            status,
            selected_option_id,
            ..
        }) = delta.approval_card
        {
            assert_eq!(approval_id, first.approval_id);
            assert_eq!(status, ApprovalCardStatus::Cancelled);
            assert_eq!(selected_option_id, None);
            assert!(!cancelled, "duplicate cancellation update");
            cancelled = true;
        } else if delta.kind == TimelineItemKind::AssistantMessage {
            assert_eq!(delta.text_delta.as_deref(), Some("first-cancelled-on-wire"));
            wire_confirmed = true;
        }
    }
    f.quiet().await;
    let decision = f
        .client
        .approval_decide(
            &f.session_id,
            &second.approval_id,
            PermissionDecisionInput::Selected {
                option_id: "second-option".to_owned(),
            },
        )
        .await
        .expect("second approval remains independently actionable");
    assert!(decision.applied);
    f.expect_text(&[
        "second-selected-on-wire",
        "assistant-part-1",
        "assistant-part-2",
    ])
    .await;
    f.expect_terminal(None).await;
    f.expect_stop_reason("end_turn");
    f.quiet().await;
    f.stop().await;
}

#[tokio::test]
async fn acp_015_cancels_before_and_after_ack_and_preserves_request_order() {
    for scenario in ["cancel-before", "cancel-after", "cancel-early"] {
        let mut f = Fixture::v2().await;
        f.prompt(scenario).await;
        if scenario == "cancel-early" {
            // 等宿主入队确认，立刻取消。此时 ACP 桩仍扣住插入确认。
            f.cancel().await;
            f.expect_text(&["cancel-ready"]).await;
        } else {
            f.expect_text(&["cancel-ready"]).await;
            f.cancel().await;
        }
        if scenario != "cancel-after" {
            f.expect_text(&["cancel-rpc-error-sent"]).await;
            f.quiet().await;
            f.release("cancel-terminal");
        }
        f.expect_terminal(None).await;
        f.expect_stop_reason("cancelled");
        f.quiet().await;
        let counters = read_mock_counters(&f.tmp.sub("counters"));
        assert_eq!(
            counters,
            [
                "initialize",
                "session_new",
                "session_prompt",
                "session_cancel_after_prompt"
            ]
        );
        f.prompt("recovered").await;
        f.expect_text(&["assistant-part-1", "assistant-part-2"])
            .await;
        f.expect_terminal(None).await;
        f.quiet().await;
        f.stop().await;
    }
}

#[tokio::test]
async fn acp_017_normalizes_unknown_stops_and_allows_the_next_turn() {
    let mut f = Fixture::v2().await;
    let mut previous = None;
    for scenario in ["stop-missing", "stop-null", "stop-unknown", "recovered"] {
        f.prompt(scenario).await;
        let turn = f
            .expect_text(&["assistant-part-1", "assistant-part-2"])
            .await;
        assert!(previous.is_none_or(|previous| turn > previous));
        previous = Some(turn);
        let end = f.expect_terminal(None).await.delta;
        assert_eq!(end.turn_index, turn);
        f.expect_stop_reason(if scenario == "recovered" {
            "end_turn"
        } else {
            "unknown"
        });
        f.quiet().await;
    }
    f.stop().await;
}

#[tokio::test]
async fn acp_016_017_fatal_turns_are_isolated_from_recovery() {
    for (scenario, reason) in [
        ("foreign-idle", "超时"),
        ("no-ack", "超时"),
        ("approval-timeout", "超时"),
        ("close-before", "传输通道已关闭"),
        ("close-after", "传输通道已关闭"),
        ("bad-ack", "载荷无效"),
        ("v1-ack", "载荷无效"),
        ("bad-state", "状态更新缺少状态"),
        ("bad-envelope", "载荷无效"),
        ("oversized", "超过安全上限"),
        ("stop-error", "前台运行失败"),
    ] {
        let mut f = Fixture::open("AURIGA_MOCK_ACP_V2", Duration::from_secs(2)).await;
        f.prompt(scenario).await;
        let native = f.native_id();
        let old_pid = native
            .split('-')
            .nth(2)
            .expect("mock PID")
            .parse()
            .expect("numeric PID");
        let mut timed_out_approval = None;
        match scenario {
            "foreign-idle" => {
                f.expect_text(&["assistant-part-1", "assistant-part-2"])
                    .await;
                f.quiet().await;
            }
            "no-ack" => {
                f.expect_text(&[
                    "assistant-part-1",
                    "assistant-part-2",
                    "terminal-without-ack",
                ])
                .await;
                f.quiet().await;
            }
            "approval-timeout" => {
                let deadline = Instant::now() + WAIT;
                loop {
                    let delta = f.delta(deadline).await.delta;
                    assert!(!terminal(&delta));
                    if let Some(card) = delta.approval_card {
                        assert_eq!(card.status, ApprovalCardStatus::Pending);
                        timed_out_approval = Some(card.approval_id);
                        break;
                    }
                }
                f.quiet().await;
            }
            "close-after" => {
                f.expect_text(&["active-before-close"]).await;
                f.quiet().await;
                f.release("close-active");
            }
            "stop-error" => {
                f.expect_text(&["assistant-part-1", "assistant-part-2"])
                    .await;
            }
            _ => {}
        }
        if let Some(approval_id) = timed_out_approval {
            let deadline = Instant::now() + WAIT;
            loop {
                let delta = f.delta(deadline).await.delta;
                assert!(
                    !terminal(&delta),
                    "approval remained pending when the turn failed"
                );
                if let Some(card) = delta.approval_card {
                    assert_eq!(card.approval_id, approval_id);
                    assert_eq!(card.status, ApprovalCardStatus::Cancelled);
                    assert_eq!(card.selected_option_id, None);
                    break;
                }
            }
        }
        f.expect_terminal(Some(reason)).await;
        if scenario == "stop-error" {
            f.expect_stop_reason("error");
        }
        assert!(
            !f.host.process_registry().is_pid_managed(old_pid),
            "old connection remains managed after {scenario}"
        );
        f.quiet().await;
        if scenario == "no-ack" {
            assert!(
                read_mock_counters(&f.tmp.sub("counters"))
                    .iter()
                    .any(|tag| tag == "attempted_stale_ack")
            );
        }
        recover_after_fatal_turn(f, scenario).await;
    }
}

async fn recover_after_fatal_turn(mut f: Fixture, scenario: &str) {
    let native_id = f.native_id();
    f.prompt("recovered").await;
    f.expect_text(&["assistant-part-1", "assistant-part-2"])
        .await;
    f.expect_terminal(None).await;
    f.expect_stop_reason("end_turn");
    assert_eq!(f.native_id(), native_id);
    f.quiet().await;
    assert_eq!(
        read_mock_counters(&f.tmp.sub("counters"))
            .iter()
            .filter(|tag| *tag == "initialize")
            .count(),
        2,
        "recovery must use a new ACP connection after {scenario}"
    );
    f.stop().await;
}

#[tokio::test]
async fn acp_011_v1_fallback_drains_replay_and_delivers_live_child_activity() {
    let mut f = Fixture::open("AURIGA_MOCK_ACP_REPLAY", Duration::from_secs(4)).await;
    f.prompt("[BURST:2]").await;
    let first_end = expect_v1_turn(&mut f, &["b0|", "b1|"]).await;
    let native_id = f.native_id();
    f.host.app().unload_session(&f.session_id).await;
    let mut client = InProcessProtocolClient::connect_local_owner(&f.host).await;
    assert!(
        client
            .subscribe_cursor(SUBSCRIPTION, &f.session_id, None)
            .await
            .is_none()
    );
    f.client = client;
    f.prompt("[BURST:3]").await;
    f.expect_adjacent_child_activity("startup-delegation").await;
    let second_end = expect_v1_turn(&mut f, &["b0|", "b1|", "b2|"]).await;
    assert_eq!(second_end.stamp.generation(), first_end.stamp.generation());
    assert_eq!(f.native_id(), native_id);
    f.quiet().await;
    assert_eq!(
        read_mock_counters(&f.tmp.sub("counters")),
        [
            "initialize",
            "session_new",
            "session_prompt",
            "initialize",
            "session_load",
            "session_prompt",
        ]
    );
    f.stop().await;
}

async fn expect_v1_turn(f: &mut Fixture, expected: &[&str]) -> Delta {
    let deadline = Instant::now() + WAIT;
    let mut received = Vec::new();
    loop {
        let frame = f.delta(deadline).await;
        if terminal(&frame.delta) {
            assert!(frame.delta.item_key.ends_with(":turn_end"), "{frame:?}");
            assert!(
                frame
                    .delta
                    .text_delta
                    .as_deref()
                    .unwrap_or_default()
                    .is_empty()
            );
            assert_eq!(received, expected);
            return frame;
        }
        if frame.delta.kind == TimelineItemKind::AssistantMessage {
            received.push(frame.delta.text_delta.expect("v1 text delta"));
        }
    }
}
