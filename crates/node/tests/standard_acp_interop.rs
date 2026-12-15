//! 通用标准 ACP（v1/v2）互操作端到端测试套件（通过真实宿主会话泵与 `mock` / `mock-v2` 受管子进程运行，零占用内置 `"codex"` ID）。

mod support;

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use auriga_harness_protocol::MAX_ACP_LINE_BYTES;
use auriga_node::test_support::LocalPeerEvidence;
use auriga_node::test_support::control_port::{ApprovalAuditDecision, ControlStore};
use auriga_node::test_support::harness::{HarnessLaunchSpec, HarnessPort, HarnessStreamEvent};
use auriga_node::test_support::harness_adapter::HostHarnessAdapter;
use auriga_node::test_support::host_paths::HostPaths;
use auriga_node::test_support::logging::{RotatingLogConfig, RotatingLogWriter};
use auriga_node::test_support::{HeadlessHost, HeadlessHostConfig};
use auriga_platform::env::LoginEnvSnapshot;
use auriga_platform::process::ManagedProcessRegistry;
use auriga_protocol::{
    ApprovalCardPayload, ApprovalCardStatus, ClientFrame, ClientKind, CommandPayload,
    CommandResponse, ContractErrorCategory, CursorStreamFrame, HelloFrame, PermissionDecisionInput,
    ServerFrame, SessionCancelParams, SessionCreateParams, SessionListParams, SessionPromptParams,
    StreamResumeCursor, TimelineDelta, TimelineItemKind, TurnIdleWarningPayload, WatchState,
    WatchTopic,
};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64_STANDARD};
use serde_json::Value;
use support::{
    InProcessProtocolClient, TempTestDir, live_os_process_ids, mock_harness_registry,
    read_mock_counters,
};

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
        Self::open_with_options(mode, request_timeout, request_timeout, true, "mock").await
    }

    async fn open_harness(mode: &str, request_timeout: Duration, harness_id: &str) -> Self {
        Self::open_with_options(mode, request_timeout, request_timeout, true, harness_id).await
    }

    async fn open_with_approval_suspension(
        mode: &str,
        request_timeout: Duration,
        turn_idle_timeout: Duration,
        suspend_timeout_during_approval: bool,
    ) -> Self {
        Self::open_with_options(
            mode,
            request_timeout,
            turn_idle_timeout,
            suspend_timeout_during_approval,
            "mock",
        )
        .await
    }

    async fn open_with_options(
        mode: &str,
        request_timeout: Duration,
        turn_idle_timeout: Duration,
        suspend_timeout_during_approval: bool,
        harness_id: &str,
    ) -> Self {
        Self::open_with_timeouts(
            mode,
            request_timeout,
            turn_idle_timeout,
            suspend_timeout_during_approval,
            Duration::from_secs(10),
            harness_id,
        )
        .await
    }

    async fn open_with_timeouts(
        mode: &str,
        request_timeout: Duration,
        turn_idle_timeout: Duration,
        suspend_timeout_during_approval: bool,
        soft_cancel_grace_timeout: Duration,
        harness_id: &str,
    ) -> Self {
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
        let mut config = HeadlessHostConfig::for_paths(paths).expect("host config");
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
        config.harness_turn_idle_timeout = turn_idle_timeout;
        config.harness_approval_timeout = if suspend_timeout_during_approval {
            None
        } else {
            Some(turn_idle_timeout)
        };
        config.harness_soft_cancel_grace_timeout = soft_cancel_grace_timeout;
        let host = HeadlessHost::start(config).expect("start host");
        let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
        let CommandResponse::SessionCreate(created) = client
            .send_command(CommandPayload::SessionCreate(SessionCreateParams {
                workspace_path: workspace.to_string_lossy().into_owned(),
                harness_id: harness_id.to_owned(),
                title: None,
                model: None,
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
                session_options: std::collections::BTreeMap::new(),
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
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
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
                    auriga_protocol::SubagentStatus::Completed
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

    async fn current_idle_warning(&self) -> Option<TurnIdleWarningPayload> {
        let mut watch_client = InProcessProtocolClient::connect_local_owner(&self.host).await;
        let initial = watch_client
            .subscribe_watch("watch-idle-snapshot", WatchTopic::SessionsSummary)
            .await
            .expect("initial SessionsSummary snapshot");
        let ServerFrame::WatchUpdate {
            state: WatchState::SessionsSummary(summary),
            ..
        } = initial
        else {
            panic!("expected SessionsSummary WatchUpdate, got {initial:?}");
        };
        summary
            .into_iter()
            .find(|s| s.session_id == self.session_id)
            .and_then(|s| s.idle_warning)
    }

    async fn wait_idle_warning(&self, expect_present: bool) -> Option<TurnIdleWarningPayload> {
        let mut watch_client = InProcessProtocolClient::connect_local_owner(&self.host).await;
        let initial = watch_client
            .subscribe_watch("watch-idle-warning", WatchTopic::SessionsSummary)
            .await
            .expect("initial SessionsSummary snapshot");
        if let ServerFrame::WatchUpdate {
            state: WatchState::SessionsSummary(summary),
            ..
        } = initial
            && let Some(item) = summary
                .into_iter()
                .find(|s| s.session_id == self.session_id)
            && item.idle_warning.is_some() == expect_present
        {
            return item.idle_warning;
        }
        let deadline = Instant::now() + WAIT;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            assert!(
                !remaining.is_zero(),
                "timed out waiting idle_warning={expect_present} for {}",
                self.session_id
            );
            let Some(frame) = watch_client.next_frame(remaining).await else {
                continue;
            };
            if let ServerFrame::WatchUpdate {
                state: WatchState::SessionsSummary(summary),
                ..
            } = frame
                && let Some(item) = summary
                    .into_iter()
                    .find(|s| s.session_id == self.session_id)
                && item.idle_warning.is_some() == expect_present
            {
                return item.idle_warning;
            }
        }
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
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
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
            "mock-v2",
            "acp-subagent:startup-child",
        ),
    ] {
        let mut f = Fixture::open_harness(mode, Duration::from_secs(4), harness_id).await;
        f.prompt("delegated-child-activity").await;
        f.expect_adjacent_child_activity(delegation_id).await;
        if harness_id == "mock-v2" {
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
    let mut f =
        Fixture::open_harness("AURIGA_MOCK_ACP_V2", Duration::from_secs(4), "mock-v2").await;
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
        let mut f = open_fatal_fixture(scenario).await;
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

    verify_foreign_idle_soft_warning_and_explicit_cancel().await;
}

async fn verify_foreign_idle_soft_warning_and_explicit_cancel() {
    // D8：外部会话噪音更新不重置看门狗；静默满阈值仅发软提示且不自动强杀，主动 cancel 超宽限期后才强杀并可恢复。
    let mut f_foreign_idle = Fixture::open_with_timeouts(
        "AURIGA_MOCK_ACP_V2",
        Duration::from_secs(4),
        Duration::from_millis(800),
        true,
        Duration::from_millis(600),
        "mock",
    )
    .await;
    f_foreign_idle.prompt("foreign-idle").await;
    let native = f_foreign_idle.native_id();
    let old_pid = native
        .split('-')
        .nth(2)
        .expect("mock PID")
        .parse()
        .expect("numeric PID");
    f_foreign_idle
        .expect_text(&["assistant-part-1", "assistant-part-2"])
        .await;
    let warning = f_foreign_idle
        .wait_idle_warning(true)
        .await
        .expect("foreign-idle soft warning");
    assert!(warning.idle_secs >= 1);
    assert!(
        f_foreign_idle
            .host
            .process_registry()
            .is_pid_managed(old_pid),
        "soft warning must not auto-kill active ACP process"
    );
    f_foreign_idle.cancel().await;
    f_foreign_idle
        .expect_terminal(Some("软取消宽限期超时"))
        .await;
    assert!(
        !f_foreign_idle
            .host
            .process_registry()
            .is_pid_managed(old_pid),
        "explicit cancel exceeding soft-cancel grace must kill process"
    );
    f_foreign_idle.quiet().await;
    recover_after_fatal_turn(f_foreign_idle, "foreign-idle").await;
}

async fn open_fatal_fixture(scenario: &str) -> Fixture {
    if scenario == "approval-timeout" {
        Fixture::open_with_approval_suspension(
            "AURIGA_MOCK_ACP_V2",
            Duration::from_secs(4),
            Duration::from_millis(1500),
            false,
        )
        .await
    } else {
        Fixture::open("AURIGA_MOCK_ACP_V2", Duration::from_secs(4)).await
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

#[tokio::test]
async fn acp_022_split_rpc_timeout_and_v1_v2_watchdog_reset() {
    verify_acp022_v1_watchdog().await;
    verify_acp022_v2_watchdog().await;
    verify_acp022_soft_warning_cleared_on_activity().await;
    verify_acp022_no_ack_short_timeout().await;
}

async fn verify_acp022_v1_watchdog() {
    let mut f_v1 = Fixture::open_with_timeouts(
        "AURIGA_MOCK_ACP_REPLAY",
        Duration::from_millis(800),
        Duration::from_millis(900),
        true,
        Duration::from_millis(600),
        "mock",
    )
    .await;
    f_v1.prompt("[ACP022_V1_LONG_TURN]").await;
    expect_v1_turn(
        &mut f_v1,
        &["v1-step-0|", "v1-step-1|", "v1-step-2|", "v1-step-3|"],
    )
    .await;
    f_v1.quiet().await;

    let native_v1 = f_v1.native_id();
    let old_v1_pid: u32 = native_v1
        .split('-')
        .nth(2)
        .expect("v1 mock pid")
        .parse()
        .expect("numeric pid");
    f_v1.prompt("[ACP022_V1_IDLE_STALL]").await;
    let deadline = Instant::now() + WAIT;
    loop {
        let delta = f_v1.delta(deadline).await.delta;
        if delta.kind == TimelineItemKind::AssistantMessage
            && delta.text_delta.as_deref() == Some("v1-stalled-start")
        {
            break;
        }
    }
    let warning = f_v1
        .wait_idle_warning(true)
        .await
        .expect("v1 idle soft warning");
    assert!(warning.idle_secs >= 1);
    assert!(
        f_v1.host.process_registry().is_pid_managed(old_v1_pid),
        "v1 soft idle warning must not auto-kill healthy ACP process"
    );
    f_v1.cancel().await;
    f_v1.expect_terminal(Some("软取消宽限期超时")).await;
    assert!(!f_v1.host.process_registry().is_pid_managed(old_v1_pid));
    f_v1.stop().await;
}

async fn verify_acp022_soft_warning_cleared_on_activity() {
    let mut f = Fixture::open_with_approval_suspension(
        "AURIGA_MOCK_ACP_V2",
        Duration::from_secs(4),
        Duration::from_millis(800),
        true,
    )
    .await;
    f.prompt("ack-first").await;
    let native = f.native_id();
    let pid: u32 = native
        .split('-')
        .nth(2)
        .expect("mock pid")
        .parse()
        .expect("numeric pid");
    f.expect_text(&["assistant-part-1", "assistant-part-2"])
        .await;
    let warning = f
        .wait_idle_warning(true)
        .await
        .expect("ack-first soft warning");
    assert!(warning.idle_secs >= 1);
    assert!(f.host.process_registry().is_pid_managed(pid));

    f.release("finish-ack-first");
    assert!(f.wait_idle_warning(false).await.is_none());
    f.expect_terminal(None).await;
    f.expect_stop_reason("end_turn");
    f.stop().await;
}

async fn verify_acp022_v2_watchdog() {
    let mut f_v2 = Fixture::open_with_approval_suspension(
        "AURIGA_MOCK_ACP_V2",
        Duration::from_millis(800),
        Duration::from_millis(1800),
        true,
    )
    .await;
    f_v2.prompt("acp022-v2-long-turn").await;
    let deadline = Instant::now() + WAIT;
    let mut root_text = String::new();
    let mut child_text = String::new();
    let mut saw_child_end = false;
    loop {
        let delta = f_v2.delta(deadline).await.delta;
        if delta.item_key.ends_with(":turn_end") {
            if delta.subagent_session_id.as_deref() == Some("watch-child") {
                saw_child_end = true;
            } else if delta.subagent_session_id.is_none() {
                break;
            }
        } else if delta.kind == TimelineItemKind::AssistantMessage
            && let Some(t) = delta.text_delta.as_deref()
        {
            if delta.subagent_session_id.as_deref() == Some("watch-child") {
                child_text.push_str(t);
            } else if delta.subagent_session_id.is_none() {
                root_text.push_str(t);
            }
        }
    }
    assert_eq!(root_text, "v2-step-0|v2-step-2|v2-step-4|");
    assert_eq!(child_text, "child-progress|");
    assert!(saw_child_end);
    f_v2.expect_stop_reason("end_turn");

    f_v2.prompt("start-autonomous-drain-watchdog").await;
    f_v2.expect_text(&["assistant-part-1", "assistant-part-2"])
        .await;
    f_v2.expect_terminal(None).await;
    f_v2.expect_stop_reason("end_turn");
    f_v2.release("start-autonomous-drain-watchdog");
    f_v2.expect_text(&["drain-started|"]).await;
    f_v2.prompt("follow-up-after-drain-watchdog").await;
    f_v2.expect_text(&[
        "drain-step-0|",
        "drain-step-1|",
        "drain-step-2|",
        "drain-step-3|",
    ])
    .await;
    f_v2.expect_text(&["assistant-part-1", "assistant-part-2"])
        .await;
    f_v2.expect_terminal(None).await;
    f_v2.expect_stop_reason("end_turn");
    let CommandResponse::SessionHistoryPage(page) = f_v2
        .client
        .send_command(CommandPayload::SessionHistoryPage(
            auriga_protocol::SessionHistoryPageParams {
                session_id: f_v2.session_id.clone(),
                generation: None,
                subagent_session_id: None,
                direction: None,
                cursor_turn: None,
                turns_per_page: None,
                continuation: None,
                recovery_id: None,
                recovery_after_seq: None,
                target_seq: None,
                expanded_scopes: None,
            },
        ))
        .await
        .expect("history")
    else {
        panic!("page")
    };
    assert!(
        page.items
            .iter()
            .any(|item| item.text.contains("assistant-part-2"))
    );
    assert!(
        !page
            .items
            .iter()
            .any(|item| item.text.contains("drain-step-") || item.text.contains("drain-started|")),
        "自主活动混入后续本地执行"
    );
    f_v2.stop().await;
}

async fn verify_acp022_no_ack_short_timeout() {
    let mut f_no_ack = Fixture::open_with_approval_suspension(
        "AURIGA_MOCK_ACP_V2",
        Duration::from_millis(800),
        Duration::from_millis(3600),
        true,
    )
    .await;
    let scope = std::sync::Arc::clone(f_no_ack.host.process_registry());
    let t0 = Instant::now();
    f_no_ack.prompt("no-ack").await;
    f_no_ack
        .expect_text(&[
            "assistant-part-1",
            "assistant-part-2",
            "terminal-without-ack",
        ])
        .await;
    let updates = t0.elapsed();
    f_no_ack.expect_terminal(Some("超时")).await;
    let terminal = t0.elapsed();
    let at_terminal = scope.snapshot();
    println!(
        "HINTG-014 no_ack updates_us={} terminal_us={} registered={} drained={}",
        updates.as_micros(),
        terminal.as_micros(),
        at_terminal.registered,
        at_terminal.drained()
    );
    assert!(
        terminal < Duration::from_millis(2800),
        "v2 no-ack must fail on short request_timeout, elapsed={terminal:?}"
    );
    f_no_ack.stop().await;
    println!(
        "HINTG-014 no_ack stopped_us={} drained={}",
        t0.elapsed().as_micros(),
        scope.snapshot().drained()
    );
    assert!(scope.snapshot().drained());
}

#[tokio::test]
async fn acp_023_approval_suspension_reset_anti_deadlock_and_unbound_isolation() {
    let req_timeout = Duration::from_secs(4);
    let idle_timeout = Duration::from_millis(1600);
    verify_acp023_v1_suspend(req_timeout, idle_timeout).await;
    verify_acp023_v2_suspend_and_multi(req_timeout, idle_timeout).await;
    verify_acp023_anti_deadlock_and_unbound(req_timeout, idle_timeout).await;
}

async fn verify_acp023_v1_suspend(req_timeout: Duration, idle_timeout: Duration) {
    let mut f_v1 = Fixture::open_with_approval_suspension(
        "AURIGA_MOCK_ACP_REPLAY",
        req_timeout,
        idle_timeout,
        true,
    )
    .await;
    f_v1.prompt("[ACP023_V1_APPROVAL_SUSPEND]").await;
    let card_v1 = f_v1.expect_pending_approval("tc-v1-susp").await;
    tokio::time::sleep(Duration::from_millis(3400)).await;
    f_v1.approve(&card_v1.approval_id).await;
    expect_v1_turn(&mut f_v1, &["v1-after-suspend"]).await;
    let v1_audit = f_v1
        .host
        .control_store()
        .list_approval_audits(&f_v1.session_id)
        .expect("v1 audits");
    assert!(v1_audit.iter().any(|a| {
        a.approval_id == card_v1.approval_id
            && a.decision == ApprovalAuditDecision::Selected
            && a.selected_option_id.as_deref() == Some("second-option")
    }));
    f_v1.stop().await;
}

async fn verify_acp023_v2_suspend_and_multi(req_timeout: Duration, idle_timeout: Duration) {
    let mut f_v2 = Fixture::open_with_approval_suspension(
        "AURIGA_MOCK_ACP_V2",
        req_timeout,
        idle_timeout,
        true,
    )
    .await;
    f_v2.prompt("acp023-v2-root-approval-normal").await;
    let card_v2 = f_v2.expect_pending_approval("root-susp-tool").await;
    tokio::time::sleep(Duration::from_millis(3400)).await;
    f_v2.approve(&card_v2.approval_id).await;
    f_v2.expect_text(&["v2-root-resumed"]).await;
    f_v2.expect_terminal(None).await;

    f_v2.prompt("acp023-v2-child-approval-normal").await;
    let child_card = f_v2.expect_pending_approval("child-susp-tool").await;
    assert_eq!(
        child_card.subagent_session_id.as_deref(),
        Some("susp-child")
    );
    tokio::time::sleep(Duration::from_millis(3400)).await;
    f_v2.approve(&child_card.approval_id).await;
    let deadline = Instant::now() + WAIT;
    let mut saw_child_resumed = false;
    loop {
        let delta = f_v2.delta(deadline).await.delta;
        if delta.kind == TimelineItemKind::AssistantMessage
            && delta.subagent_session_id.as_deref() == Some("susp-child")
            && delta.text_delta.as_deref() == Some("child-resumed")
        {
            saw_child_resumed = true;
        }
        if delta.item_key.ends_with(":turn_end") && delta.subagent_session_id.is_none() {
            break;
        }
    }
    assert!(saw_child_resumed);

    f_v2.prompt("start-autonomous-drain-approval").await;
    f_v2.expect_text(&["assistant-part-1", "assistant-part-2"])
        .await;
    f_v2.expect_terminal(None).await;
    f_v2.release("start-autonomous-drain-approval");
    let drain_card = f_v2.expect_pending_approval("drain-susp-tool").await;
    f_v2.prompt("after-drain-approval").await;
    tokio::time::sleep(Duration::from_millis(3400)).await;
    f_v2.approve(&drain_card.approval_id).await;
    f_v2.expect_text(&["drain-approved-step"]).await;
    f_v2.expect_text(&["assistant-part-1", "assistant-part-2"])
        .await;
    f_v2.expect_terminal(None).await;

    f_v2.prompt("acp023-v2-multi-approval-cancel").await;
    let c1 = f_v2.expect_pending_approval("multi-tool-1").await;
    let c2 = f_v2.expect_pending_approval("multi-tool-2").await;
    tokio::time::sleep(Duration::from_millis(1800)).await;
    f_v2.release("cancel-multi-1");
    let deadline = Instant::now() + WAIT;
    loop {
        let delta = f_v2.delta(deadline).await.delta;
        if let Some(card) = delta.approval_card
            && card.approval_id == c1.approval_id
            && card.status == ApprovalCardStatus::Cancelled
        {
            break;
        }
    }
    tokio::time::sleep(Duration::from_millis(1800)).await;
    f_v2.approve(&c2.approval_id).await;
    f_v2.expect_text(&["multi-done"]).await;
    f_v2.expect_terminal(None).await;
    f_v2.stop().await;
}

async fn verify_acp023_anti_deadlock_and_unbound(req_timeout: Duration, idle_timeout: Duration) {
    let mut f_stall = Fixture::open_with_approval_suspension(
        "AURIGA_MOCK_ACP_V2",
        req_timeout,
        idle_timeout,
        true,
    )
    .await;
    f_stall
        .prompt("acp023-v2-requires-action-stall-after-clear")
        .await;
    let stall_card = f_stall.expect_pending_approval("stall-after-tool").await;
    tokio::time::sleep(Duration::from_millis(1800)).await;
    assert!(
        f_stall.current_idle_warning().await.is_none(),
        "审批挂起期间不得触发静默软提示"
    );
    f_stall.approve(&stall_card.approval_id).await;
    let stall_warn = f_stall
        .wait_idle_warning(true)
        .await
        .expect("stall-after-clear soft warning");
    assert!(stall_warn.idle_secs >= 1);
    f_stall.stop().await;

    let mut f_empty_req = Fixture::open_with_approval_suspension(
        "AURIGA_MOCK_ACP_V2",
        req_timeout,
        idle_timeout,
        true,
    )
    .await;
    f_empty_req
        .prompt("acp023-v2-requires-action-without-permission")
        .await;
    let empty_warn = f_empty_req
        .wait_idle_warning(true)
        .await
        .expect("requires_action without permission soft warning");
    assert!(empty_warn.idle_secs >= 1);
    f_empty_req.stop().await;

    let mut f_foreign = Fixture::open_with_approval_suspension(
        "AURIGA_MOCK_ACP_V2",
        req_timeout,
        idle_timeout,
        true,
    )
    .await;
    f_foreign.prompt("acp023-v2-foreign-approval-idle").await;
    let foreign_warn = f_foreign
        .wait_idle_warning(true)
        .await
        .expect("foreign approval soft warning");
    assert!(foreign_warn.idle_secs >= 1);
    assert!(
        f_foreign
            .host
            .control_store()
            .list_approval_audits(&f_foreign.session_id)
            .expect("audits")
            .is_empty()
    );
    f_foreign.stop().await;
}

#[tokio::test]
async fn acp_024_unicode_escaped_and_mixed_delegation_end_to_end() {
    let mut f = Fixture::v2().await;
    f.prompt("acp024-unicode-mixed-delegation").await;
    let deadline = Instant::now() + WAIT;
    let mut saw_uni_text = false;
    let mut saw_std_text = false;
    let mut approved_uni = false;
    let mut approved_std = false;
    let mut saw_std_end = false;
    loop {
        let delta = f.delta(deadline).await.delta;
        if let Some(card) = &delta.approval_card
            && card.status == ApprovalCardStatus::Pending
        {
            match card.subagent_session_id.as_deref() {
                Some("child-uni") => {
                    f.approve(&card.approval_id).await;
                    approved_uni = true;
                }
                Some("child\"std") => {
                    f.approve(&card.approval_id).await;
                    approved_std = true;
                }
                other => panic!("unexpected child approval scope: {other:?}"),
            }
        }
        if delta.kind == TimelineItemKind::AssistantMessage {
            match (
                delta.subagent_session_id.as_deref(),
                delta.text_delta.as_deref(),
            ) {
                (Some("child-uni"), Some("uni-child-text")) => saw_uni_text = true,
                (Some("child\"std"), Some("std-child-text")) => saw_std_text = true,
                _ => {}
            }
        }
        if delta.item_key.ends_with(":turn_end") {
            if delta.subagent_session_id.as_deref() == Some("child\"std") {
                saw_std_end = true;
            } else if delta.subagent_session_id.is_none() {
                break;
            }
        }
    }
    assert!(saw_uni_text && saw_std_text);
    assert!(approved_uni && approved_std);
    assert!(saw_std_end);
    f.stop().await;
}

#[tokio::test]
async fn acp_025_4a_direct_adapter_rejections_preserve_healthy_connection() {
    let tmp = TempTestDir::new("acp025-4a");
    let workspace = tmp.sub("ws space 中文");
    let blobs_dir = tmp.sub("blobs space 中文");
    let db_path = tmp.sub("transcript.db");
    std::fs::create_dir_all(&workspace).expect("mkdir ws");
    std::fs::create_dir_all(&blobs_dir).expect("mkdir blobs");

    let env = BTreeMap::from([("AURIGA_MOCK_ACP_V2".to_owned(), "1".to_owned())]);
    let reg = mock_harness_registry(env);
    let launch_spec_no_root = HarnessLaunchSpec {
        harness_id: "mock".to_owned(),
        workspace_path: workspace.to_string_lossy().into_owned(),
        root_session_id: None,
    };

    verify_acp025_4a_unconfigured_store_rejects(&reg, &blobs_dir, &launch_spec_no_root).await;
    verify_acp025_4a_store_guard_and_overbudget(
        &reg,
        &workspace,
        &blobs_dir,
        &db_path,
        launch_spec_no_root,
    )
    .await;
}

// 分开核对会话泵的关闭回执、桥接流结束和本登记表的实际回收。
async fn expect_direct_acp_close(
    step: &str,
    adapter: &HostHarnessAdapter,
    mut opened: auriga_node::test_support::harness::OpenedHarnessSession,
) {
    let scope = adapter.process_registry();
    let before = scope.snapshot().registered;
    let start = Instant::now();
    let receipt = opened.handle.shutdown().await;
    let closed = start.elapsed();
    let at_close = scope.snapshot();
    let stream_closed = matches!(
        tokio::time::timeout(WAIT, opened.events.recv()).await,
        Ok(None)
    );
    let after = scope.snapshot();
    println!(
        "HINTG-014 {step} before={before} close_us={} ok={} registered={} stream_end={stream_closed} elapsed_us={} drained={}",
        closed.as_micros(),
        receipt.is_ok(),
        at_close.registered,
        start.elapsed().as_micros(),
        after.drained()
    );
    receipt.expect("direct ACP shutdown");
    assert_eq!(before, 1);
    assert!(stream_closed && after.drained());
}

async fn verify_acp025_4a_unconfigured_store_rejects(
    reg: &auriga_node::test_support::harness_adapter::HarnessRegistryConfig,
    blobs_dir: &std::path::Path,
    launch_spec_no_root: &HarnessLaunchSpec,
) {
    let adapter_no_blobs = HostHarnessAdapter::with_env_and_timeout(
        ManagedProcessRegistry::new(),
        reg.clone(),
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
        Duration::from_secs(4),
    )
    .expect("driver catalog");
    let mut opened_none = adapter_no_blobs
        .start_session(launch_spec_no_root.clone())
        .await
        .expect("start without blobs_dir");
    assert_eq!(
        opened_none
            .handle
            .prompt("reject-no-blobs", &["ab1234567890cdef".to_owned()])
            .await
            .err(),
        Some(ContractErrorCategory::InternalUnavailable)
    );
    opened_none
        .handle
        .prompt("healthy-after-none", &[])
        .await
        .expect("healthy connection after None blobs_dir");
    let mut saw_end = false;
    while let Some(ev) = tokio::time::timeout(WAIT, opened_none.events.recv())
        .await
        .expect("event timeout")
    {
        if matches!(ev, HarnessStreamEvent::TurnFinished { .. }) {
            saw_end = true;
            break;
        }
    }
    assert!(saw_end);
    expect_direct_acp_close("no_blobs", &adapter_no_blobs, opened_none).await;

    let adapter_no_store = HostHarnessAdapter::with_env_and_timeout(
        ManagedProcessRegistry::new(),
        reg.clone(),
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
        Duration::from_secs(4),
    )
    .expect("driver catalog")
    .with_blobs_dir(blobs_dir.to_path_buf());
    let opened_no_store = adapter_no_store
        .start_session(launch_spec_no_root.clone())
        .await
        .expect("start without transcript_store");
    assert_eq!(
        opened_no_store
            .handle
            .prompt("reject-no-store", &["ab1234567890cdef".to_owned()])
            .await
            .err(),
        Some(ContractErrorCategory::InternalUnavailable)
    );
    expect_direct_acp_close("no_store", &adapter_no_store, opened_no_store).await;
}

async fn verify_acp025_4a_store_guard_and_overbudget(
    reg: &auriga_node::test_support::harness_adapter::HarnessRegistryConfig,
    workspace: &std::path::Path,
    blobs_dir: &std::path::Path,
    db_path: &std::path::Path,
    launch_spec_no_root: HarnessLaunchSpec,
) {
    let config = auriga_transcript_store::TranscriptStoreConfig::default();
    let store = std::sync::Arc::new(
        auriga_transcript_store::TranscriptStore::open(db_path, blobs_dir, config)
            .expect("open transcript store"),
    );
    let small_blob_id = "ab1234567890ok01";
    store
        .stage_ephemeral_blob(
            small_blob_id,
            "cli-4a",
            "application/octet-stream",
            b"tiny-binary-\x00\xff",
            i64::MAX / 2,
        )
        .expect("stage small blob");
    store
        .claim_for_session(&[small_blob_id.to_owned()], "sess-4a", "cli-4a", 1000)
        .expect("claim small blob for sess-4a");

    let adapter = HostHarnessAdapter::with_env_and_timeout(
        ManagedProcessRegistry::new(),
        reg.clone(),
        LoginEnvSnapshot::from_filtered_map(BTreeMap::new()),
        Duration::from_secs(4),
    )
    .expect("driver catalog")
    .with_blobs_dir(blobs_dir.to_path_buf())
    .with_transcript_store(std::sync::Arc::clone(&store));

    let opened_missing_root = adapter
        .start_session(launch_spec_no_root)
        .await
        .expect("start missing root_session_id");
    assert_eq!(
        opened_missing_root
            .handle
            .prompt("reject-missing-root", &[small_blob_id.to_owned()])
            .await
            .err(),
        Some(ContractErrorCategory::InvalidRequest)
    );
    expect_direct_acp_close("no_root", &adapter, opened_missing_root).await;

    let launch_spec_with_root = HarnessLaunchSpec {
        harness_id: "mock".to_owned(),
        workspace_path: workspace.to_string_lossy().into_owned(),
        root_session_id: Some("sess-4a".to_owned()),
    };
    let mut opened = adapter
        .start_session(launch_spec_with_root)
        .await
        .expect("start with blobs_dir and transcript_store");

    for bad_id in [
        "../escape",
        "tz-1234567890abcdef",
        "cm-1234567890abcdef",
        "ab1234567890missing",
    ] {
        assert_eq!(
            opened
                .handle
                .prompt("reject-bad-id", &[bad_id.to_owned()])
                .await
                .err(),
            Some(ContractErrorCategory::InvalidRequest),
            "bad_id={bad_id}"
        );
    }

    let huge_text = "A".repeat(MAX_ACP_LINE_BYTES - 256 * 1024 - 128);
    assert_eq!(
        opened
            .handle
            .prompt(&huge_text, &[small_blob_id.to_owned()])
            .await
            .err(),
        Some(ContractErrorCategory::InvalidRequest)
    );

    opened
        .handle
        .prompt("healthy-after-4a", &[])
        .await
        .expect("healthy connection after 4a rejections");
    let mut saw_end = false;
    while let Some(ev) = tokio::time::timeout(WAIT, opened.events.recv())
        .await
        .expect("event timeout")
    {
        if matches!(ev, HarnessStreamEvent::TurnFinished { .. }) {
            saw_end = true;
            break;
        }
    }
    assert!(saw_end);
    expect_direct_acp_close("after_rejections", &adapter, opened).await;
    let _ = store.shutdown();
}

struct AttachmentHostHarness {
    host: HeadlessHost,
    client: InProcessProtocolClient,
    session_id: String,
    owner_grant: auriga_node::test_support::ConnectionGrant,
    tmp: TempTestDir,
    captured_prompts_file: std::path::PathBuf,
    last_seq: u64,
    next_blob_seq: u64,
    _log_guard: tracing::subscriber::DefaultGuard,
}

impl AttachmentHostHarness {
    async fn open(prompt_caps_json: Option<&str>) -> Self {
        Self::open_version(prompt_caps_json, true).await
    }

    async fn open_version(prompt_caps_json: Option<&str>, v2: bool) -> Self {
        Self::open_with_capture(prompt_caps_json, v2, false).await
    }

    async fn open_with_capture(prompt_caps_json: Option<&str>, v2: bool, capture: bool) -> Self {
        let tmp = TempTestDir::new("acp025 附件 中文");
        let data_dir = tmp.sub("data space 中文");
        let log_dir = tmp.sub("logs space 中文");
        let workspace = tmp.sub("ws space 中文");
        std::fs::create_dir_all(&workspace).expect("create workspace");
        std::fs::create_dir_all(&log_dir).expect("create log dir");
        let captured_prompts_file = tmp.sub("captured_prompts.jsonl");

        let subscriber = tracing_subscriber::fmt()
            .with_writer(RotatingLogWriter::new(
                RotatingLogConfig::for_dir(log_dir.clone()),
                false,
            ))
            .with_ansi(false)
            .with_max_level(tracing::Level::DEBUG)
            .finish();
        let log_guard = tracing::subscriber::set_default(subscriber);

        let paths = HostPaths::from_data_dir(data_dir, log_dir).expect("isolated paths");
        let mut env = BTreeMap::from([(
            "AURIGA_MOCK_CAPTURED_PROMPTS_FILE".to_owned(),
            captured_prompts_file.to_string_lossy().into_owned(),
        )]);
        if capture {
            env.insert(
                "AURIGA_MOCK_ACP_STDIN_LOG".into(),
                tmp.sub("raw").to_string_lossy().into_owned(),
            );
        }
        if v2 {
            env.insert("AURIGA_MOCK_ACP_V2".to_owned(), "1".to_owned());
        }
        if let Some(caps) = prompt_caps_json {
            env.insert("AURIGA_MOCK_PROMPT_CAPS_JSON".to_owned(), caps.to_owned());
        }
        let mut cfg = HeadlessHostConfig::for_paths(paths).expect("host config");
        cfg.keyvault_prefer_hardware = false;
        cfg.harness_registry = mock_harness_registry(env);
        cfg.harness_request_timeout = Duration::from_secs(4);
        cfg.harness_turn_idle_timeout = Duration::from_secs(4);
        let host = HeadlessHost::start(cfg).expect("start host");

        let owner_grant = host
            .trust_gate()
            .admit_local(
                &HelloFrame::current(ClientKind::LocalWorkbench),
                &LocalPeerEvidence::InProcessChannel,
            )
            .expect("admit owner grant");
        let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
        let CommandResponse::SessionCreate(created) = client
            .send_command(CommandPayload::SessionCreate(SessionCreateParams {
                workspace_path: workspace.to_string_lossy().into_owned(),
                harness_id: "mock".to_owned(),
                title: None,
                model: None,
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
                session_options: std::collections::BTreeMap::new(),
            }))
            .await
            .expect("create session")
        else {
            panic!("expected SessionCreate");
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
            owner_grant,
            tmp,
            captured_prompts_file,
            last_seq: 0,
            next_blob_seq: 1,
            _log_guard: log_guard,
        }
    }

    async fn stage_blob(&mut self, media_type: &str, bytes: Vec<u8>) -> String {
        let id = format!("b0000000000000{:04}", self.next_blob_seq);
        self.next_blob_seq += 1;
        self.host
            .stage_ephemeral_blob_for_grant(
                &self.owner_grant,
                id.clone(),
                media_type.to_owned(),
                bytes,
                i64::MAX / 2,
            )
            .await
            .expect("stage blob");
        id
    }

    async fn send_prompt_with_blobs(
        &mut self,
        text: &str,
        blob_ids: Vec<String>,
    ) -> Result<(), ContractErrorCategory> {
        let res = self
            .client
            .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: self.session_id.clone(),
                text: text.to_owned(),
                attachment_blob_ids: blob_ids,
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            }))
            .await;
        match res {
            Ok(_) => Ok(()),
            Err((cat, _)) => Err(cat),
        }
    }

    async fn wait_turn_finished(&mut self) {
        let deadline = Instant::now() + WAIT;
        loop {
            let rem = deadline.saturating_duration_since(Instant::now());
            let frame = self
                .client
                .next_frame(rem)
                .await
                .expect("stream frame before deadline");
            if let ServerFrame::StreamDelta { frame, .. } = frame {
                let seq = frame.stamp.event_seq().get();
                assert!(seq > self.last_seq);
                self.last_seq = seq;
                if terminal(&frame.delta) {
                    assert!(frame.delta.item_key.ends_with(":turn_end"), "{frame:?}");
                    return;
                }
            }
        }
    }

    fn read_captured_prompts(&self) -> Vec<(usize, Value)> {
        let raw = std::fs::read_to_string(&self.captured_prompts_file).unwrap_or_default();
        raw.lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| {
                assert!(
                    l.len() < MAX_ACP_LINE_BYTES,
                    "outgoing ACP line exceeded 4 MiB: {}",
                    l.len()
                );
                let val: Value = serde_json::from_str(l).expect("valid captured prompt json");
                (l.len(), val)
            })
            .collect()
    }

    async fn stop(self) {
        drop(self.client);
        self.host.shutdown().await;
    }
}

#[tokio::test]
async fn ndc_002_acp_mixed_binary_text_and_image_both_generations() {
    for v2 in [false, true] {
        let mut host = AttachmentHostHarness::open_with_capture(
            Some(r#"{"image":true,"embeddedContext":true,"resourceLink":true}"#),
            v2,
            true,
        )
        .await;
        let text = "前文\n  正文";
        let png = b"\x89PNG\r\n\x1a\n\x11\x12";
        let binary = [0x00, 0x80, 0xff];
        let text_id = host
            .stage_blob("text/plain", text.as_bytes().to_vec())
            .await;
        let image_id = host.stage_blob("image/png", png.to_vec()).await;
        let bin_id = host
            .stage_blob("application/octet-stream", binary.to_vec())
            .await;
        host.send_prompt_with_blobs("mixed", vec![image_id, text_id.clone(), bin_id.clone()])
            .await
            .unwrap();
        host.wait_turn_finished().await;
        let wire = host.read_captured_prompts();
        let sid = host
            .host
            .control_store()
            .get_session(&host.session_id)
            .unwrap()
            .unwrap()
            .native_session_id
            .unwrap();
        let raw = std::fs::read_to_string(host.tmp.sub("raw")).unwrap();
        host.stop().await;
        assert_eq!(wire.len(), 1);
        let requests: Vec<_> = raw
            .lines()
            .map(|line| {
                let (pid, json) = line.split_once('\t').unwrap();
                (pid, serde_json::from_str::<Value>(json).unwrap())
            })
            .collect();
        let prompts: Vec<_> = requests
            .iter()
            .filter(|(_, v)| v["method"] == "session/prompt")
            .collect();
        assert_eq!(prompts.len(), 1);
        let (pid, sent) = prompts[0];
        assert!(sent == &wire[0].1 && sent["params"]["sessionId"] == sid);
        assert!(sid.starts_with(&format!("mock-native-{pid}-")));
        let opens: Vec<_> = requests
            .iter()
            .filter(|(p, v)| p == pid && v["method"] == "session/new")
            .collect();
        assert_eq!(opens.len(), 1);
        let open = &opens[0].1;
        assert_eq!(open["params"].get("mcpServers").is_none(), v2);
        assert!(open["id"].is_u64() && sent["id"].as_u64() > open["id"].as_u64());
        let blocks = wire[0].1["params"]["prompt"].as_array().unwrap();
        assert_eq!(blocks.len(), 4);
        assert!(blocks[0]["type"] == "text" && blocks[0]["text"] == "mixed");
        assert!(blocks[1]["type"] == "image" && blocks[1]["mimeType"] == "image/png");
        assert!(
            blocks[1]["data"] == BASE64_STANDARD.encode(png),
            "inline image changed"
        );
        assert!(blocks[2]["type"] == "resource" && blocks[2]["resource"]["text"] == text);
        let link = &blocks[3];
        for (obj, id) in [(&blocks[2]["resource"], &text_id), (link, &bin_id)] {
            let uri = obj["uri"].as_str().unwrap();
            assert!(
                uri.starts_with("file:///") && uri.ends_with(&format!("/blobs/{}/{id}", &id[..2]))
            );
        }
        assert_eq!(link["type"], "resource_link");
        assert_eq!(link["mimeType"], "application/octet-stream");
        assert_eq!(link["name"], bin_id);
        assert_eq!(link["size"], binary.len());
        assert!(link.get("data").is_none());
    }
}

#[tokio::test]
async fn ndc_002_acp_single_and_total_inline_limit_both_generations() {
    const LIMIT: usize = 2 * 1024 * 1024;
    for v2 in [false, true] {
        let mut host = AttachmentHostHarness::open_version(
            Some(r#"{"image":true,"embeddedContext":true,"resourceLink":true}"#),
            v2,
        )
        .await;
        for (index, (prefix, extra)) in [(0, 0), (0, 1), (1024, 0), (1024, 1)]
            .into_iter()
            .enumerate()
        {
            let mut ids = Vec::new();
            if prefix != 0 {
                ids.push(host.stage_blob("text/plain", vec![b'a'; prefix]).await);
            }
            let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
            bytes.resize(LIMIT - prefix + extra, 0x33);
            let id = host.stage_blob("image/png", bytes.clone()).await;
            ids.push(id.clone());
            host.send_prompt_with_blobs("inline limit", ids)
                .await
                .unwrap();
            host.wait_turn_finished().await;
            let wire = host.read_captured_prompts();
            assert_eq!(wire.len(), index + 1);
            let blocks = wire[index].1["params"]["prompt"].as_array().unwrap();
            assert_eq!(blocks.len(), 2 + usize::from(prefix != 0));
            assert_eq!(blocks[0]["text"], "inline limit");
            if prefix != 0 {
                assert_eq!(blocks[1]["type"], "resource");
                assert!(
                    blocks[1]["resource"]["text"] == "a".repeat(prefix),
                    "text resource changed"
                );
            }
            let tail = blocks.last().unwrap();
            if extra == 0 {
                assert_eq!(tail["type"], "image");
                assert!(
                    tail["data"] == BASE64_STANDARD.encode(&bytes),
                    "inline image changed"
                );
            } else {
                assert_eq!(tail["type"], "resource_link");
                assert_eq!(tail["name"], id);
                assert_eq!(tail["size"], bytes.len());
            }
        }
        host.stop().await;
    }
}

#[tokio::test]
async fn acp_025_4b_staged_attachments_tiering_active_payloads_and_budget_e2e() {
    verify_acp025_inline_degrade_and_overbudget().await;
    verify_acp025_active_payloads_and_unsupported().await;
}

async fn verify_acp025_inline_degrade_and_overbudget() {
    let mut h_all = AttachmentHostHarness::open(Some(
        r#"{"image":true,"embeddedContext":true,"resourceLink":true}"#,
    ))
    .await;

    let mut png_bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    png_bytes.extend_from_slice(b"png-body-secret-9001");
    let mut jpg_bytes = vec![0xFF, 0xD8, 0xFF, 0xE0];
    jpg_bytes.extend_from_slice(b"jpg-body");
    let mut gif_bytes = b"GIF89a".to_vec();
    gif_bytes.extend_from_slice(b"gif-body");
    let mut webp_bytes = b"RIFF\x00\x00\x00\x00WEBP".to_vec();
    webp_bytes.extend_from_slice(b"webp-body");

    let text_secret = "AURIGA_SECRET_ATTACHMENT_TEXT_7731 测试文本";
    let svg_secret =
        "<svg xmlns=\"http://www.w3.org/2000/svg\"><script>AURIGA_SECRET_SVG_7731</script></svg>";

    let id_png = h_all.stage_blob("text/plain", png_bytes.clone()).await;
    let id_jpg = h_all
        .stage_blob("application/octet-stream", jpg_bytes)
        .await;
    let id_gif = h_all
        .stage_blob("application/octet-stream", gif_bytes)
        .await;
    let id_webp = h_all
        .stage_blob("application/octet-stream", webp_bytes)
        .await;
    let id_txt = h_all
        .stage_blob("text/plain", text_secret.as_bytes().to_vec())
        .await;
    let id_svg = h_all
        .stage_blob("image/svg+xml", svg_secret.as_bytes().to_vec())
        .await;

    h_all
        .send_prompt_with_blobs(
            "inspect attachments",
            vec![id_png, id_jpg, id_gif, id_webp, id_txt, id_svg],
        )
        .await
        .expect("send inline attachments");
    h_all.wait_turn_finished().await;

    let captured = h_all.read_captured_prompts();
    assert_eq!(captured.len(), 1);
    let prompt = captured[0].1["params"]["prompt"]
        .as_array()
        .expect("prompt array");
    assert_eq!(prompt.len(), 7);
    assert_eq!(prompt[0]["type"], "text");
    assert_eq!(prompt[0]["text"], "inspect attachments");
    assert_eq!(prompt[1]["type"], "image");
    assert_eq!(prompt[1]["mimeType"], "image/png");
    assert_eq!(
        BASE64_STANDARD
            .decode(prompt[1]["data"].as_str().expect("b64"))
            .expect("decode png"),
        png_bytes
    );
    assert_eq!(prompt[2]["type"], "image");
    assert_eq!(prompt[2]["mimeType"], "image/jpeg");
    assert_eq!(prompt[3]["type"], "image");
    assert_eq!(prompt[3]["mimeType"], "image/gif");
    assert_eq!(prompt[4]["type"], "image");
    assert_eq!(prompt[4]["mimeType"], "image/webp");
    assert_eq!(prompt[5]["type"], "resource");
    assert_eq!(
        prompt[5]["resource"]["mimeType"],
        "text/plain; charset=utf-8"
    );
    assert_eq!(prompt[5]["resource"]["text"], text_secret);
    let text_uri = prompt[5]["resource"]["uri"].as_str().expect("resource uri");
    assert!(text_uri.starts_with("file:///"), "{text_uri}");
    assert!(text_uri.contains("%E9%99%84%E4%BB%B6"), "{text_uri}");
    assert_eq!(prompt[6]["type"], "resource");
    assert_eq!(
        prompt[6]["resource"]["mimeType"],
        "text/plain; charset=utf-8"
    );

    verify_acp025_degrade_and_overbudget_cases(&mut h_all, text_secret).await;
    h_all.stop().await;
}

async fn verify_acp025_degrade_and_overbudget_cases(
    h_all: &mut AttachmentHostHarness,
    text_secret: &str,
) {
    let mut big_png = b"\x89PNG\r\n\x1a\n".to_vec();
    big_png.resize(2 * 1024 * 1024 + 1, 0x33);
    let mut tail_bad_utf8 = vec![b'U'; 4500];
    tail_bad_utf8.extend_from_slice(&[0xFF, 0xFE, 0x00, 0x01]);
    let mut near_2m_png_1 = b"\x89PNG\r\n\x1a\n".to_vec();
    near_2m_png_1.resize(1_950_000, 0x41);
    let mut near_2m_png_2 = b"\x89PNG\r\n\x1a\n".to_vec();
    near_2m_png_2.resize(1_950_000, 0x42);

    let id_big_png = h_all.stage_blob("image/png", big_png).await;
    let id_zero = h_all
        .stage_blob("application/octet-stream", Vec::new())
        .await;
    let id_tail_bad = h_all.stage_blob("text/plain", tail_bad_utf8).await;
    let id_bin = h_all
        .stage_blob("application/octet-stream", vec![0x00, 0x80, 0xFF])
        .await;
    let id_near_1 = h_all.stage_blob("image/png", near_2m_png_1).await;
    let id_near_2 = h_all.stage_blob("image/png", near_2m_png_2).await;

    h_all
        .send_prompt_with_blobs(
            "degrade boundary",
            vec![
                id_big_png.clone(),
                id_zero,
                id_tail_bad,
                id_bin,
                id_near_1,
                id_near_2,
            ],
        )
        .await
        .expect("send degrade boundary");
    h_all.wait_turn_finished().await;

    let captured = h_all.read_captured_prompts();
    assert_eq!(captured.len(), 2);
    let (frame_len, ref msg2) = captured[1];
    assert!(frame_len < MAX_ACP_LINE_BYTES);
    let p2 = msg2["params"]["prompt"].as_array().expect("prompt 2");
    assert_eq!(p2.len(), 7);
    assert_eq!(p2[1]["type"], "resource_link");
    assert_eq!(p2[1]["mimeType"], "image/png");
    assert_eq!(p2[1]["name"], id_big_png);
    assert_eq!(p2[1]["size"], 2 * 1024 * 1024 + 1);
    assert_eq!(p2[2]["type"], "resource_link");
    assert_eq!(p2[2]["mimeType"], "application/octet-stream");
    assert_eq!(p2[2]["size"], 0);
    assert_eq!(p2[3]["type"], "resource_link");
    assert_eq!(p2[3]["mimeType"], "application/octet-stream");
    assert_eq!(p2[4]["type"], "resource_link");
    assert_eq!(p2[4]["mimeType"], "application/octet-stream");
    assert_eq!(p2[5]["type"], "image");
    assert_eq!(p2[6]["type"], "resource_link");
    assert_eq!(p2[6]["mimeType"], "image/png");

    verify_acp025_inline_budget_and_overframe(h_all, text_secret).await;
}

async fn verify_acp025_inline_budget_and_overframe(
    h_all: &mut AttachmentHostHarness,
    text_secret: &str,
) {
    let mut big_txt = "T".repeat(1_310_000);
    big_txt.push_str(text_secret);
    let id_big_png_2 = h_all
        .stage_blob(
            "image/png",
            b"\x89PNG\r\n\x1a\n"
                .iter()
                .copied()
                .chain(std::iter::repeat_n(0x41, 1_950_000))
                .collect(),
        )
        .await;
    let id_big_txt_2 = h_all.stage_blob("text/plain", big_txt.into_bytes()).await;
    h_all
        .send_prompt_with_blobs(
            "total inline budget degrade",
            vec![id_big_png_2.clone(), id_big_txt_2.clone()],
        )
        .await
        .expect("send total inline budget degrade");
    h_all.wait_turn_finished().await;
    let cap_degrade = h_all.read_captured_prompts();
    assert_eq!(cap_degrade.len(), 3);
    let p3 = cap_degrade[2].1["params"]["prompt"]
        .as_array()
        .expect("prompt 3");
    assert_eq!(p3[1]["type"], "image");
    assert_eq!(p3[2]["type"], "resource_link");
    assert_eq!(p3[2]["name"], id_big_txt_2);

    // 即使全部附件均已降级为 resource_link，总帧仍超 3.75 MiB 上限时必须在写入下行前返回 InvalidRequest。
    // 因上行控制面受 MAX_CONTROL_FRAME_BYTES (256 KiB) 限制，此处通过宿主 Adapter 句柄直接注入超长文本演练下行 3.75 MiB 守卫。
    let mut over_ids = Vec::new();
    for _ in 0..4 {
        over_ids.push(
            h_all
                .stage_blob("application/octet-stream", vec![0x00, 0x01])
                .await,
        );
    }
    let store = h_all.host.transcript_store().expect("transcript store");
    store
        .claim_for_session(
            &over_ids,
            &h_all.session_id,
            h_all.owner_grant.client_id(),
            2000,
        )
        .expect("claim over_ids for session");
    let huge_prompt_text = "B".repeat(MAX_ACP_LINE_BYTES - 256 * 1024 - 160);
    let direct_over = h_all
        .host
        .harness_adapter()
        .start_session(HarnessLaunchSpec {
            harness_id: "mock".to_owned(),
            workspace_path: h_all
                .tmp
                .sub("ws space 中文")
                .to_string_lossy()
                .into_owned(),
            root_session_id: Some(h_all.session_id.clone()),
        })
        .await
        .expect("open direct session for 3.75 MiB check");
    assert_eq!(
        direct_over
            .handle
            .prompt(&huge_prompt_text, &over_ids)
            .await
            .err(),
        Some(ContractErrorCategory::InvalidRequest)
    );
    direct_over
        .handle
        .shutdown()
        .await
        .expect("shutdown direct_over");
    h_all
        .send_prompt_with_blobs("still healthy after overbudget", Vec::new())
        .await
        .expect("healthy after overbudget");
    h_all.wait_turn_finished().await;
    assert_eq!(h_all.read_captured_prompts().len(), 4);
    assert!(
        !h_all
            .tmp
            .sub("data space 中文")
            .join("runtime/staged-attachments")
            .exists(),
        "standard ACP must keep attachments inline or refer to the permanent Blob"
    );

    let log_text = std::fs::read_to_string(h_all.tmp.sub("logs space 中文").join("auriga.log"))
        .expect("read log");
    assert!(!log_text.contains("AURIGA_SECRET_ATTACHMENT_TEXT_7731"));
    assert!(!log_text.contains("AURIGA_SECRET_SVG_7731"));
    assert!(!log_text.contains("png-body-secret-9001"));
    assert!(!log_text.contains("b0000000000000"));
}

async fn verify_acp025_active_payloads_and_unsupported() {
    let mut png_bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    png_bytes.extend_from_slice(b"png-body-secret-9001");
    let svg_secret =
        "<svg xmlns=\"http://www.w3.org/2000/svg\"><script>AURIGA_SECRET_SVG_7731</script></svg>";
    let html_secret = "<!DOCTYPE html><html><body>AURIGA_SECRET_HTML_7731</body></html>";
    let xml_secret = "<?xml version=\"1.0\"?><root>AURIGA_SECRET_XML_7731</root>";

    let mut h_img_link = AttachmentHostHarness::open(Some(
        r#"{"image":true,"embeddedContext":false,"resourceLink":true}"#,
    ))
    .await;
    let id_svg2 = h_img_link
        .stage_blob("image/png", svg_secret.as_bytes().to_vec())
        .await;
    let id_html = h_img_link
        .stage_blob("text/html", html_secret.as_bytes().to_vec())
        .await;
    let id_xml = h_img_link
        .stage_blob("application/xml", xml_secret.as_bytes().to_vec())
        .await;
    h_img_link
        .send_prompt_with_blobs("active payloads", vec![id_svg2, id_html, id_xml])
        .await
        .expect("send active payloads");
    h_img_link.wait_turn_finished().await;
    let cap_il = h_img_link.read_captured_prompts();
    assert_eq!(cap_il.len(), 1);
    let pil = cap_il[0].1["params"]["prompt"].as_array().expect("pil");
    for block in &pil[1..=3] {
        assert_eq!(block["type"], "resource_link");
        assert_eq!(block["mimeType"], "text/plain; charset=utf-8");
    }
    h_img_link.stop().await;

    let mut h_none = AttachmentHostHarness::open(Some(
        r#"{"image":false,"embeddedContext":false,"resourceLink":false}"#,
    ))
    .await;
    let id_n1 = h_none.stage_blob("image/png", png_bytes).await;
    assert_eq!(
        h_none
            .send_prompt_with_blobs("unsup-png", vec![id_n1])
            .await
            .err(),
        Some(ContractErrorCategory::CapabilityUnsupported)
    );
    let id_n2 = h_none
        .stage_blob("text/plain", b"plain text".to_vec())
        .await;
    assert_eq!(
        h_none
            .send_prompt_with_blobs("unsup-txt", vec![id_n2])
            .await
            .err(),
        Some(ContractErrorCategory::CapabilityUnsupported)
    );
    let id_n3 = h_none
        .stage_blob("image/svg+xml", svg_secret.as_bytes().to_vec())
        .await;
    assert_eq!(
        h_none
            .send_prompt_with_blobs("unsup-svg", vec![id_n3])
            .await
            .err(),
        Some(ContractErrorCategory::CapabilityUnsupported)
    );
    h_none
        .send_prompt_with_blobs("still healthy after unsupported", Vec::new())
        .await
        .expect("healthy after unsupported");
    h_none.wait_turn_finished().await;
    assert_eq!(h_none.read_captured_prompts().len(), 1);
    h_none.stop().await;

    verify_acp025_img_only_unsupported(svg_secret).await;
}

/// 验证仅开启 `image=true`（关闭 `embeddedContext` 与 `resourceLink`）时超限 PNG 与虚假 SVG 均被显式拒绝且连接保持健康。
async fn verify_acp025_img_only_unsupported(svg_secret: &str) {
    let mut h_img_only = AttachmentHostHarness::open(Some(
        r#"{"image":true,"embeddedContext":false,"resourceLink":false}"#,
    ))
    .await;
    let mut over_png = b"\x89PNG\r\n\x1a\n".to_vec();
    over_png.resize(2 * 1024 * 1024 + 1, 0x55);
    let id_over = h_img_only.stage_blob("image/png", over_png).await;
    assert_eq!(
        h_img_only
            .send_prompt_with_blobs("unsup-over-png", vec![id_over])
            .await
            .err(),
        Some(ContractErrorCategory::CapabilityUnsupported)
    );
    let id_svg3 = h_img_only
        .stage_blob("image/png", svg_secret.as_bytes().to_vec())
        .await;
    assert_eq!(
        h_img_only
            .send_prompt_with_blobs("unsup-svg-img-only", vec![id_svg3])
            .await
            .err(),
        Some(ContractErrorCategory::CapabilityUnsupported)
    );
    h_img_only
        .send_prompt_with_blobs("healthy after img-only reject", Vec::new())
        .await
        .expect("healthy after img-only reject");
    h_img_only.wait_turn_finished().await;
    assert_eq!(h_img_only.read_captured_prompts().len(), 1);
    h_img_only.stop().await;
}

#[tokio::test]
async fn acp_028_finite_approval_timeout_and_nonblocking_two_phase_soft_cancel() {
    verify_acp028_finite_approval_timeout().await;
    verify_acp028_nonblocking_two_phase_soft_cancel().await;
}

async fn verify_acp028_finite_approval_timeout() {
    let tmp = TempTestDir::new("acp028-app-timeout");
    let workspace = tmp.sub("ws");
    std::fs::create_dir_all(&workspace).expect("mkdir ws");
    let paths = HostPaths::from_data_dir(tmp.sub("data"), tmp.sub("logs")).expect("paths");
    let env = BTreeMap::from([
        ("AURIGA_MOCK_ACP_V2".to_owned(), "1".to_owned()),
        (
            "AURIGA_MOCK_ACP_GATE_DIR".to_owned(),
            tmp.path.to_string_lossy().into_owned(),
        ),
        (
            "AURIGA_MOCK_COUNTERS_FILE".to_owned(),
            tmp.sub("counters").to_string_lossy().into_owned(),
        ),
    ]);
    let mut cfg = HeadlessHostConfig::for_paths(paths).expect("host config");
    cfg.keyvault_prefer_hardware = false;
    cfg.harness_registry = mock_harness_registry(env);
    cfg.harness_request_timeout = Duration::from_secs(4);
    cfg.harness_turn_idle_timeout = Duration::from_secs(4);
    cfg.harness_approval_timeout = Some(Duration::from_millis(600));
    let host = HeadlessHost::start(cfg).expect("start finite approval host");
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;
    let CommandResponse::SessionCreate(created) = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: workspace.to_string_lossy().into_owned(),
            harness_id: "mock".to_owned(),
            title: None,
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("create session")
    else {
        panic!("expected SessionCreate");
    };
    let sid = created.session_id;
    assert!(
        client
            .subscribe_cursor(SUBSCRIPTION, &sid, None)
            .await
            .is_none()
    );
    let t_start = Instant::now();
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.clone(),
            text: "approval-timeout".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt approval-timeout");
    let mut saw_failed_timeout = false;
    let deadline = Instant::now() + WAIT;
    while Instant::now() < deadline {
        let frame = client.next_frame(WAIT).await.expect("frame timeout");
        if let ServerFrame::StreamDelta { frame, .. } = frame
            && frame.delta.item_key.ends_with(":error")
        {
            let reason = frame.delta.text_delta.as_deref().unwrap_or_default();
            assert!(reason.contains("超时"), "reason={reason}");
            saw_failed_timeout = true;
            break;
        }
    }
    assert!(saw_failed_timeout);
    assert!(
        t_start.elapsed() < Duration::from_millis(2800),
        "finite approval_timeout must trigger well before turn_idle_timeout (4s)"
    );
    drop(client);
    host.shutdown().await;
}

async fn verify_acp028_nonblocking_two_phase_soft_cancel() {
    let tmp_hang = TempTestDir::new("acp028-soft-cancel-hang");
    let ws_hang = tmp_hang.sub("ws");
    std::fs::create_dir_all(&ws_hang).expect("mkdir ws_hang");
    let paths_hang =
        HostPaths::from_data_dir(tmp_hang.sub("data"), tmp_hang.sub("logs")).expect("paths_hang");
    let env_hang = BTreeMap::from([
        ("AURIGA_MOCK_ACP_V2".to_owned(), "1".to_owned()),
        (
            "AURIGA_MOCK_ACP_GATE_DIR".to_owned(),
            tmp_hang.path.to_string_lossy().into_owned(),
        ),
        (
            "AURIGA_MOCK_COUNTERS_FILE".to_owned(),
            tmp_hang.sub("counters").to_string_lossy().into_owned(),
        ),
    ]);
    let mut cfg_hang = HeadlessHostConfig::for_paths(paths_hang).expect("host config");
    cfg_hang.keyvault_prefer_hardware = false;
    cfg_hang.harness_registry = mock_harness_registry(env_hang);
    cfg_hang.harness_request_timeout = Duration::from_secs(4);
    cfg_hang.harness_turn_idle_timeout = Duration::from_secs(10);
    cfg_hang.harness_soft_cancel_grace_timeout = Duration::from_millis(1000);
    let host_hang = HeadlessHost::start(cfg_hang).expect("start hang host");
    let mut client_hang = InProcessProtocolClient::connect_local_owner(&host_hang).await;
    let CommandResponse::SessionCreate(created_h) = client_hang
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws_hang.to_string_lossy().into_owned(),
            harness_id: "mock".to_owned(),
            title: None,
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("create hang session")
    else {
        panic!("expected SessionCreate");
    };
    let sid_h = created_h.session_id;
    assert!(
        client_hang
            .subscribe_cursor(SUBSCRIPTION, &sid_h, None)
            .await
            .is_none()
    );
    client_hang
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_h.clone(),
            text: "soft-cancel-hang".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("prompt soft-cancel-hang");

    let (old_pid, grandchild_pid) =
        wait_acp028_hang_pids(&host_hang, &mut client_hang, &sid_h, &tmp_hang).await;
    verify_acp028_cancel_kill_and_recover(
        &host_hang,
        &mut client_hang,
        &sid_h,
        old_pid,
        grandchild_pid,
    )
    .await;
    drop(client_hang);
    host_hang.shutdown().await;
}

async fn wait_acp028_hang_pids(
    host_hang: &HeadlessHost,
    client_hang: &mut InProcessProtocolClient,
    sid_h: &str,
    tmp_hang: &TempTestDir,
) -> (u32, u32) {
    let mut native_pid = None;
    let dl_start = Instant::now() + WAIT;
    while Instant::now() < dl_start {
        if let ServerFrame::StreamDelta { frame, .. } =
            client_hang.next_frame(WAIT).await.expect("frame timeout")
            && frame.delta.text_delta.as_deref() == Some("hanging-turn-started")
        {
            let info = host_hang
                .control_store()
                .get_session(sid_h)
                .expect("get session")
                .expect("session row");
            let nat = info.native_session_id.expect("native id");
            native_pid = nat.split('-').nth(2).and_then(|p| p.parse::<u32>().ok());
            break;
        }
    }
    let old_pid = native_pid.expect("mock pid");
    let gc_pid_file = tmp_hang.sub("grandchild.pid");
    let gc_dl = Instant::now() + WAIT;
    let grandchild_pid = loop {
        if let Ok(raw) = std::fs::read_to_string(&gc_pid_file)
            && let Ok(pid) = raw.trim().parse::<u32>()
        {
            break pid;
        }
        assert!(Instant::now() < gc_dl, "grandchild.pid not written");
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    assert!(host_hang.process_registry().is_pid_managed(old_pid));
    assert!(host_hang.process_registry().is_pid_managed(grandchild_pid));
    (old_pid, grandchild_pid)
}

async fn verify_acp028_cancel_kill_and_recover(
    host_hang: &HeadlessHost,
    client_hang: &mut InProcessProtocolClient,
    sid_h: &str,
    old_pid: u32,
    grandchild_pid: u32,
) {
    let cancel_t0 = Instant::now();
    client_hang
        .send_command(CommandPayload::SessionCancel(SessionCancelParams {
            session_id: sid_h.to_owned(),
        }))
        .await
        .expect("nonblocking cancel succeeds");
    assert!(
        cancel_t0.elapsed() < Duration::from_millis(600),
        "cancel() must not block on grace period: elapsed={:?}",
        cancel_t0.elapsed()
    );

    let mut saw_hang_failed = false;
    let dl_end = Instant::now() + WAIT;
    while Instant::now() < dl_end {
        if let ServerFrame::StreamDelta { frame, .. } =
            client_hang.next_frame(WAIT).await.expect("frame timeout")
            && frame.delta.item_key.ends_with(":error")
        {
            saw_hang_failed = true;
            break;
        }
    }
    assert!(saw_hang_failed);
    assert!(!host_hang.process_registry().is_pid_managed(old_pid));
    assert!(!host_hang.process_registry().is_pid_managed(grandchild_pid));

    client_hang
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid_h.to_owned(),
            text: "recovered-after-hang".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("recover new turn after force kill");
    let mut saw_recovered = false;
    let dl_rec = Instant::now() + WAIT;
    while Instant::now() < dl_rec {
        if let ServerFrame::StreamDelta { frame, .. } =
            client_hang.next_frame(WAIT).await.expect("frame timeout")
            && frame.delta.item_key.ends_with(":turn_end")
        {
            saw_recovered = true;
            break;
        }
    }
    assert!(saw_recovered);
}

#[tokio::test]
async fn acp_029_ansi_prefilter_and_duplicate_escaped_delegation_e2e() {
    let mut f = Fixture::v2().await;
    f.prompt("acp029-ansi-dup-delegation").await;
    let deadline = Instant::now() + WAIT;
    let mut saw_child_text = false;
    let mut saw_child_end = false;
    let mut saw_root_text = false;
    loop {
        let delta = f.delta(deadline).await.delta;
        if delta.kind == TimelineItemKind::AssistantMessage
            && delta.subagent_session_id.as_deref() == Some("ansi-dup-child")
            && delta.text_delta.as_deref() == Some("ansi-dup-child-ok")
        {
            saw_child_text = true;
        } else if delta.kind == TimelineItemKind::AssistantMessage
            && delta.subagent_session_id.is_none()
            && delta.text_delta.as_deref() == Some("ansi-dup-root-ok")
        {
            saw_root_text = true;
        } else if delta.item_key.ends_with(":turn_end") {
            if delta.subagent_session_id.as_deref() == Some("ansi-dup-child") {
                saw_child_end = true;
            } else if delta.subagent_session_id.is_none() {
                break;
            }
        }
    }
    assert!(saw_child_text && saw_child_end && saw_root_text);
    f.stop().await;
}

#[tokio::test]
async fn acp_030_cross_session_attachment_guard_e2e() {
    let mut h_all = AttachmentHostHarness::open(Some(
        r#"{"image":true,"embeddedContext":true,"resourceLink":true}"#,
    ))
    .await;

    // 在同一个 HeadlessHost 中创建第二个会话 B，并在会话 B 下转正敏感附件 blob_B。
    let ws_b = h_all.tmp.sub("ws-b");
    std::fs::create_dir_all(&ws_b).expect("mkdir ws-b");
    let CommandResponse::SessionCreate(created_b) = h_all
        .client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: ws_b.to_string_lossy().into_owned(),
            harness_id: "mock".to_owned(),
            title: None,
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("create session B")
    else {
        panic!("expected SessionCreate B");
    };
    let sid_b = created_b.session_id;
    let blob_b = "b99999999999990001";
    h_all
        .host
        .stage_ephemeral_blob_for_grant(
            &h_all.owner_grant,
            blob_b.to_owned(),
            "text/plain".to_owned(),
            b"CROSS_SESSION_SECRET_B".to_vec(),
            i64::MAX / 2,
        )
        .await
        .expect("stage blob_b");
    let store = h_all.host.transcript_store().expect("transcript store");
    store
        .claim_for_session(
            &[blob_b.to_owned()],
            &sid_b,
            h_all.owner_grant.client_id(),
            2000,
        )
        .expect("claim blob_b for session B");

    // 会话 A 还有未转正的临时 Blob。
    let temp_a = "b99999999999990002";
    h_all
        .host
        .stage_ephemeral_blob_for_grant(
            &h_all.owner_grant,
            temp_a.to_owned(),
            "text/plain".to_owned(),
            b"TEMP_UNCLAIMED_SECRET".to_vec(),
            i64::MAX / 2,
        )
        .await
        .expect("stage temp_a");

    // 注意：此处控制面 claim_for_session 自身会拦截他人会话已认领或临时 Blob，
    // 为真实演练下行 Adapter 门面第二道纵深防线，我们测试：① 控制面直接透传已由他人占有的 blob_b；
    // ② 通过 HostHarnessAdapter 直接使用会话 A 的 root_session_id 发起包含 blob_b / temp_a / tz-* / cm-* 的请求均被拦截。
    assert_eq!(
        h_all
            .client
            .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: h_all.session_id.clone(),
                text: "cross-session-via-control-plane".to_owned(),
                attachment_blob_ids: vec![blob_b.to_owned()],
                effort: None,
                turn_options: std::collections::BTreeMap::new(),
            }))
            .await
            .err()
            .map(|(cat, _)| cat),
        Some(ContractErrorCategory::InvalidRequest)
    );
    assert_eq!(h_all.read_captured_prompts().len(), 0);

    verify_acp030_direct_adapter_guard(&h_all, &[blob_b, temp_a]).await;

    // 原会话 A 仍保持健康，后续正常回合成功完成且日志零泄漏。
    h_all
        .send_prompt_with_blobs("healthy after cross-session reject", Vec::new())
        .await
        .expect("healthy after cross-session reject");
    h_all.wait_turn_finished().await;
    assert_eq!(h_all.read_captured_prompts().len(), 1);
    let log_text =
        std::fs::read_to_string(h_all.tmp.sub("logs space 中文").join("auriga.log")).expect("log");
    assert!(!log_text.contains("CROSS_SESSION_SECRET_B"));
    assert!(!log_text.contains("TEMP_UNCLAIMED_SECRET"));
    h_all.stop().await;
}

async fn verify_acp030_direct_adapter_guard(h_all: &AttachmentHostHarness, extra_ids: &[&str]) {
    let opened_a = h_all
        .host
        .harness_adapter()
        .start_session(HarnessLaunchSpec {
            harness_id: "mock".to_owned(),
            workspace_path: h_all
                .tmp
                .sub("ws space 中文")
                .to_string_lossy()
                .into_owned(),
            root_session_id: Some(h_all.session_id.clone()),
        })
        .await
        .expect("start direct session A");
    for forbidden in extra_ids
        .iter()
        .copied()
        .chain(["tz-1234567890abcdef", "cm-1234567890abcdef"])
    {
        assert_eq!(
            opened_a
                .handle
                .prompt("cross-session-direct", &[forbidden.to_owned()])
                .await
                .err(),
            Some(ContractErrorCategory::InvalidRequest),
            "forbidden={forbidden}"
        );
    }
    opened_a
        .handle
        .shutdown()
        .await
        .expect("shutdown direct session A");
}

#[allow(clippy::too_many_lines)]
async fn verify_standard_acp_restore_zero_loopback(use_load_fallback: bool) {
    let tag = if use_load_fallback {
        "acp-load-zero-loopback"
    } else {
        "acp-resume-zero-loopback"
    };
    let tmp = TempTestDir::new(tag);
    let workspace = tmp.sub("workspace");
    std::fs::create_dir_all(&workspace).expect("create workspace");
    let wire_log = tmp.sub("wire.log");
    let pid_log = tmp.sub("pids.log");
    let counters_file = tmp.sub("counters");
    let restore_extra_file = tmp.sub("restore-extra.json");

    let paths =
        HostPaths::from_data_dir(tmp.sub("data"), tmp.sub("logs")).expect("isolated host paths");
    let mut env = BTreeMap::from([
        ("AURIGA_MOCK_ACP_B03_PROFILE".to_owned(), "agy".to_owned()),
        (
            "AURIGA_MOCK_ACP_WIRE_LOG".to_owned(),
            wire_log.to_string_lossy().into_owned(),
        ),
        (
            "AURIGA_MOCK_PID_LOG".to_owned(),
            pid_log.to_string_lossy().into_owned(),
        ),
        (
            "AURIGA_MOCK_COUNTERS_FILE".to_owned(),
            counters_file.to_string_lossy().into_owned(),
        ),
        (
            "AURIGA_MOCK_ACP_RESTORE_EXTRA_FILE".to_owned(),
            restore_extra_file.to_string_lossy().into_owned(),
        ),
    ]);
    if use_load_fallback {
        env.insert("AURIGA_MOCK_UNSUPPORTED_RESUME".to_owned(), "1".to_owned());
    }

    let mut config = HeadlessHostConfig::for_paths(paths).expect("host config");
    config.keyvault_prefer_hardware = false;
    config.harness_registry = mock_harness_registry(env);
    let host = HeadlessHost::start(config).expect("start restore interop host");
    let mut client = InProcessProtocolClient::connect_local_owner(&host).await;

    let CommandResponse::SessionCreate(created) = client
        .send_command(CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: workspace.to_string_lossy().into_owned(),
            harness_id: "mock".to_owned(),
            title: None,
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("create session")
    else {
        panic!("expected SessionCreate response");
    };
    let sid = created.session_id;
    assert!(
        client
            .subscribe_cursor("restore-sub-1", &sid, None)
            .await
            .is_none()
    );

    // 首轮常规对话：确认 session/new 返回的初始 Observed 态。
    client
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.clone(),
            text: "turn-1-before-unload".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("turn 1 prompt");

    let mut last_cursor = None;
    let deadline = Instant::now() + WAIT;
    while Instant::now() < deadline {
        if let Some(ServerFrame::StreamDelta { frame, .. }) =
            client.next_frame(Duration::from_secs(4)).await
        {
            last_cursor = Some(frame.stamp);
            if terminal(&frame.delta) {
                break;
            }
        }
    }
    let resume_cursor = last_cursor.expect("first turn terminal delta");

    let CommandResponse::SessionList(list_before) = client
        .send_command(CommandPayload::SessionList(SessionListParams::default()))
        .await
        .expect("session list before unload")
    else {
        panic!("expected SessionList");
    };
    let summary_before = list_before
        .sessions
        .iter()
        .find(|s| s.session_id == sid)
        .expect("session summary before unload");
    assert_eq!(summary_before.model.as_deref(), Some("gemini-3.1-pro"));
    assert_eq!(summary_before.permission_mode.as_deref(), Some("edit"));

    // 卸载会话并让模拟对端在 session/resume / session/load 返回新的 Observed 配置。
    host.app().unload_session(&sid).await;
    let updated_restore_extra = serde_json::json!({
        "models": {
            "currentModelId": "gemini-3.1-flash",
            "availableModels": [
                { "modelId": "gemini-3.1-pro", "name": "Gemini 3.1 Pro" },
                { "modelId": "gemini-3.1-flash", "name": "Gemini 3.1 Flash" }
            ]
        },
        "modes": {
            "currentModeId": "plan",
            "availableModes": [
                { "id": "plan", "name": "Plan Mode" },
                { "id": "edit", "name": "Edit Mode" }
            ]
        }
    });
    std::fs::write(
        &restore_extra_file,
        serde_json::to_vec(&updated_restore_extra).expect("encode restore extra"),
    )
    .expect("write restore extra");

    let mut client2 = InProcessProtocolClient::connect_local_owner(&host).await;
    assert!(
        client2
            .subscribe_cursor(
                "restore-sub-2",
                &sid,
                Some(StreamResumeCursor {
                    generation: resume_cursor.generation(),
                    last_event_seq: resume_cursor.event_seq().get(),
                }),
            )
            .await
            .is_none()
    );

    // 恢复后的首轮常规会话：只读/无覆写下触发 resume_session 并运行常规 session/prompt。
    client2
        .send_command(CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.clone(),
            text: "turn-2-after-restore".to_owned(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        }))
        .await
        .expect("turn 2 prompt");

    let deadline2 = Instant::now() + WAIT;
    let mut restored_done = false;
    while Instant::now() < deadline2 {
        if let Some(ServerFrame::StreamDelta { frame, .. }) =
            client2.next_frame(Duration::from_secs(4)).await
            && terminal(&frame.delta)
        {
            restored_done = true;
            break;
        }
    }
    assert!(restored_done, "restored turn must reach terminal");

    // 1. 验证上行 Observed 状态已被恢复响应单向刷新为最新值。
    let CommandResponse::SessionList(list_after) = client2
        .send_command(CommandPayload::SessionList(SessionListParams::default()))
        .await
        .expect("session list after restore")
    else {
        panic!("expected SessionList after restore");
    };
    let summary_after = list_after
        .sessions
        .iter()
        .find(|s| s.session_id == sid)
        .expect("session summary after restore");
    assert_eq!(summary_after.model.as_deref(), Some("gemini-3.1-flash"));
    assert_eq!(summary_after.permission_mode.as_deref(), Some("plan"));

    // 2. 检查子进程实收参数，既禁止额外设置请求，也禁止直接在恢复或提示中回写观测值。
    let wire_text = std::fs::read_to_string(&wire_log).expect("read wire log");
    let requests: Vec<_> = wire_text
        .lines()
        .filter_map(|line| line.strip_prefix("RPC:session/"))
        .map(|line| {
            let (method, raw) = line.split_once(':').expect("session RPC");
            let mut params: Value = serde_json::from_str(raw).expect("session params");
            params
                .as_object_mut()
                .expect("object")
                .retain(|_, v| !v.is_null());
            (method, params)
        })
        .collect();
    assert_eq!(requests.len(), if use_load_fallback { 5 } else { 4 });
    let cwd = requests[0].1["cwd"].as_str().expect("session cwd");
    let native_id = requests[1].1["sessionId"].as_str().expect("native session");
    assert!(!cwd.is_empty() && !native_id.is_empty());
    let prompt = |text: &str| {
        serde_json::json!({
            "sessionId": native_id, "prompt": [{"type": "text", "text": text}]
        })
    };
    let restore = serde_json::json!({"cwd": cwd, "mcpServers": [], "sessionId": native_id});
    let mut expected = vec![
        ("new", serde_json::json!({"cwd": cwd, "mcpServers": []})),
        ("prompt", prompt("turn-1-before-unload")),
        ("resume", restore.clone()),
    ];
    if use_load_fallback {
        expected.push(("load", restore));
    }
    expected.push(("prompt", prompt("turn-2-after-restore")));
    for ((method, params), (expected_method, body)) in requests.into_iter().zip(expected) {
        assert_eq!(method, expected_method);
        assert!(params == body, "session/{method} 出现额外载荷或参数不符");
    }

    let counters = read_mock_counters(&counters_file);
    if use_load_fallback {
        assert_eq!(
            counters,
            [
                "initialize",
                "session_new",
                "session_prompt",
                "initialize",
                "session_load",
                "session_prompt",
            ]
        );
    } else {
        assert_eq!(
            counters,
            [
                "initialize",
                "session_new",
                "session_prompt",
                "initialize",
                "session_resume",
                "session_prompt",
            ]
        );
    }

    drop(client);
    drop(client2);
    host.shutdown().await;

    // 3. 验证受管 mock ACP 进程树已全部退出归零。
    let pids: Vec<u32> = std::fs::read_to_string(&pid_log)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| line.trim().parse::<u32>().ok())
        .collect();
    assert!(!pids.is_empty(), "应记录至少两个受管子进程 PID");
    let live = live_os_process_ids().expect("enumerate OS processes");
    let leaked: Vec<u32> = pids.into_iter().filter(|pid| live.contains(pid)).collect();
    assert!(
        leaked.is_empty(),
        "shutdown 后受管子进程树应彻底清零，残留：{leaked:?}"
    );
}

#[tokio::test]
async fn acp_resume_and_load_refresh_observed_without_loopback_override() {
    verify_standard_acp_restore_zero_loopback(false).await;
    verify_standard_acp_restore_zero_loopback(true).await;
}
