//! DBND-007/008。两条真实本机连接，只有最末端驱动由可控夹具替代。
use super::*;
use api::{CapabilityObservation as Observation, SessionOptionScope as Scope};
use auriga_protocol::{
    ExternalSessionPromptParams, HarnessReloadEnvParams, SessionHistoryPageParams,
    SessionOptionScopeWire, SessionSteerParams, TimelineItemKind,
};
use tokio::sync::oneshot;

const UNSUPPORTED: ContractErrorCategory = ContractErrorCategory::CapabilityUnsupported;
const INVALID: ContractErrorCategory = ContractErrorCategory::InvalidRequest;
const SHARED: &str = "shared";
const NATIVE: &str = "receipt:external";

#[path = "bindings/reconnect.rs"]
mod reconnect;

#[derive(Default, PartialEq, Eq)]
pub(super) enum NextTurn {
    #[default]
    Complete,
    Reject,
    Hold,
    Waiting,
}

#[derive(Default)]
pub(super) struct Dispatch {
    pub(super) fork_answer: Option<Result<Observation, DriverError>>,
    pub(super) fork_entry_missing: bool,
    pub(super) fork_negotiation_barrier: Option<(oneshot::Sender<()>, oneshot::Receiver<()>)>,
    pub(super) events: std::sync::Weak<Mutex<Option<api::mpsc::Sender<api::HarnessStreamEvent>>>>,
    pub(super) next_fork: Option<Result<String, DriverError>>,
    pub(super) effort_answer: Option<Result<Observation, DriverError>>,
    pub(super) fork_barrier: Option<(oneshot::Sender<()>, oneshot::Receiver<()>)>,
    pub(super) forks: usize,
    pub(super) reviews: usize,
    pub(super) reject_resume: bool,
    pub(super) failed_resumes: usize,
    pub(super) inputs: Vec<(String, Vec<String>)>,
    pub(super) next_turn: NextTurn,
    pub(super) held: Option<api::mpsc::Sender<api::HarnessStreamEvent>>,
    pub(super) steers: Vec<(String, Vec<String>, String)>,
    pub(super) raw_projection: Option<api::HarnessCapabilities>,
    pub(super) projection_reads: usize,
    pub(super) reject_steer: bool,
    pub(super) steer_barrier: Option<(oneshot::Sender<()>, oneshot::Receiver<()>)>,
}

impl api::ForkApi for Sample {
    fn fork_latest(
        &self,
        spec: api::HarnessLaunchSpec,
        source: String,
    ) -> BoxFuture<'_, Result<String, DriverError>> {
        assert_eq!(source, "receipt:1");
        assert!(spec.root_session_id.is_some());
        let (barrier, result) = {
            let mut calls = self.calls();
            calls.binding.forks += 1;
            (
                calls.binding.fork_barrier.take(),
                calls
                    .binding
                    .next_fork
                    .take()
                    .unwrap_or(Err(DriverError::CapabilityUnsupported)),
            )
        };
        Box::pin(async move {
            if let Some((started, release)) = barrier {
                started.send(()).unwrap();
                release.await.unwrap();
            }
            result
        })
    }
}

fn fork_request(sid: &str) -> CommandPayload {
    CommandPayload::SessionFork(auriga_protocol::SessionForkParams {
        session_id: sid.into(),
        use_worktree: Some(false),
        base_branch: None,
        new_branch: None,
    })
}

#[tokio::test]
async fn dbnd_r1_active_fork_denial_refreshes_only_the_source() {
    for (answer, lose_entry, expected_forks) in [
        (Ok(Observation::Unsupported), false, 0),
        (Err(DriverError::CapabilityUnsupported), false, 0),
        (Ok(Observation::Supported), true, 0),
        (Ok(Observation::Supported), false, 1),
    ] {
        let mut rig = Rig::configured(
            true,
            false,
            Some(Scope::Turn),
            Some(api::Capability::ForkLatest),
        )
        .await;
        let sid = rig.first().await;
        let sibling = rig.first().await;
        let mut watch = rig.observer().await;
        let mut reader = InProcessProtocolClient::connect_local_owner(&rig.host).await;
        let hub = rig.host.app().session_hub().clone();
        let revisions = Revisions::new(&hub);
        let before = revisions.current();
        let adapter = rig.host.harness_adapter();
        let workspace =
            auriga_platform::paths::canonicalize_workspace_path(Path::new(&rig.workspace))
                .unwrap()
                .to_string_lossy()
                .into_owned();
        let source_supports_fork = || {
            adapter
                .capabilities_for_binding(
                    HarnessLaunchSpec {
                        harness_id: ID.into(),
                        workspace_path: workspace.clone(),
                        root_session_id: Some(sid.clone()),
                    },
                    Some("receipt:1"),
                )
                .unwrap()
                .supports_fork
        };
        assert!(rig.caps(&sid).supports_fork && source_supports_fork());
        let (entered, started) = oneshot::channel();
        let (release, blocked) = oneshot::channel();
        rig.sample.calls().binding.fork_negotiation_barrier = Some((entered, blocked));
        rig.sample.calls().binding.fork_answer = Some(answer);
        tokio::join!(
            rejected(&mut rig.client, fork_request(&sid), UNSUPPORTED),
            async {
                tokio::time::timeout(WAIT, started).await.unwrap().unwrap();
                assert!(read_initial(&mut reader, &sid).await.supports_fork);
                assert_eq!(revisions.current(), before);
                assert!(
                    hub.live_summaries()[&sid]
                        .capabilities
                        .as_ref()
                        .unwrap()
                        .supports_fork
                );
                assert!(source_supports_fork());
                assert_eq!(rig.sample.calls().binding.forks, 0);
                rig.sample.calls().binding.fork_entry_missing = lose_entry;
                release.send(()).unwrap();
            }
        );
        let first = revisions.current();
        rig.sample.calls().binding.fork_entry_missing = false;
        assert_eq!(rig.sample.calls().negotiations, 1);
        assert_eq!(rig.sample.calls().binding.forks, expected_forks);
        assert!(!source_supports_fork());
        assert!(!rig.caps(&sid).supports_fork);
        assert!(!rig.check_reads(&sid, &mut watch).await.supports_fork);
        let mut fresh = InProcessProtocolClient::connect_local_owner(&rig.host).await;
        assert!(!read_initial(&mut fresh, &sid).await.supports_fork);
        assert_eq!(first, [before[0] + 1, before[1] + 1]);
        rejected(&mut rig.client, fork_request(&sid), UNSUPPORTED).await;
        assert_eq!(revisions.current(), first);
        assert!(rig.caps(&sibling).supports_fork);
        assert_eq!(hub.live_summaries().len(), 2);
        assert_eq!(rig.sample.calls().binding.forks, expected_forks);
        assert!(rig.sample.calls().resumes.is_empty());
        drop((watch, fresh, reader));
        rig.finish_with_probes(1).await;
    }
}

#[tokio::test]
async fn dbnd_r1_active_fork_temporary_or_replaced_negotiation_does_not_narrow() {
    for reload in [true, false] {
        let mut rig = Rig::configured(
            true,
            false,
            Some(Scope::Turn),
            Some(api::Capability::ForkLatest),
        )
        .await;
        let sid = rig.first().await;
        let revisions = Revisions::new(rig.host.app().session_hub());
        let mut updater = InProcessProtocolClient::connect_local_owner(&rig.host).await;
        let (entered, started) = oneshot::channel();
        let (release, blocked) = oneshot::channel();
        rig.sample.calls().binding.fork_negotiation_barrier = Some((entered, blocked));
        rig.sample.calls().binding.fork_answer = Some(if reload {
            Ok(Observation::Unsupported)
        } else {
            Err(DriverError::InternalUnavailable)
        });
        let ((), before) = tokio::join!(
            rejected(
                &mut rig.client,
                fork_request(&sid),
                ContractErrorCategory::InternalUnavailable
            ),
            async {
                tokio::time::timeout(WAIT, started).await.unwrap().unwrap();
                if reload {
                    let CommandResponse::HarnessReloadEnv(result) = updater
                        .send_command(CommandPayload::HarnessReloadEnv(HarnessReloadEnvParams {
                            harness_id: Some(ID.into()),
                        }))
                        .await
                        .unwrap()
                    else {
                        panic!("reload")
                    };
                    assert_eq!(result.reloaded_harness_ids, [ID]);
                }
                let current = revisions.current();
                release.send(()).unwrap();
                current
            }
        );
        assert_eq!(revisions.current(), before);
        assert!(rig.caps(&sid).supports_fork);
        assert_eq!(rig.sample.calls().binding.forks, 0);
        rig.sample.calls().binding.next_fork = Some(Ok("receipt:forked".into()));
        assert!(matches!(
            rig.client.send_command(fork_request(&sid)).await.unwrap(),
            CommandResponse::SessionFork(_)
        ));
        assert_eq!(rig.sample.calls().binding.forks, 1);
        assert!(rig.sample.calls().resumes.is_empty());
        drop(updater);
        rig.finish_with_probes(2).await;
    }
}

#[tokio::test]
async fn dbnd_r1_cold_options_do_not_turn_into_plain_input_after_unload() {
    let mut rig = Rig::with_scope(true, false, Some(Scope::Session)).await;
    let sid = rig.first().await;
    rig.sample.calls().reject = Some(Failure::new(DriverError::CapabilityUnsupported));
    assert_eq!(
        rig.update(&sid, patch("", "", &[(SHARED, "changed")]))
            .await,
        Err(UNSUPPORTED)
    );
    let before = rig.caps(&sid);
    assert!(
        before
            .option_descriptors
            .iter()
            .any(|d| d.key == SHARED && d.scope == SessionOptionScopeWire::Turn)
    );
    rig.host.app().unload_session(&sid).await;
    for value in ["base", "changed"] {
        let blob = rig.stage(value).await;
        rejected(
            &mut rig.client,
            prompt(&sid, "wrong", Some(value), Some(blob.clone())),
            INVALID,
        )
        .await;
        assert!(rig.sample.calls().resumes.is_empty());
        assert!(rig.sample.calls().binding.inputs.is_empty());
        rig.release_unclaimed(&blob).await;
    }
    rig.open(&sid).await.unwrap();
    rig.update(&sid, patch("", "", &[(SHARED, "changed")]))
        .await
        .unwrap();
    assert_eq!(rig.sample.calls().resumes.len(), 1);
    rig.finish().await;
}

#[tokio::test]
async fn dbnd_r1_cold_turn_retry_uses_new_binding_before_stripping_defaults() {
    for value in ["base", "changed"] {
        let mut rig = Rig::with_scope(true, false, Some(Scope::Turn)).await;
        let sid = rig.first().await;
        refuse_turn(
            &mut rig,
            &sid,
            prompt(&sid, "first", Some("changed"), None),
            false,
        )
        .await;
        rig.host.app().unload_session(&sid).await;
        rig.client = InProcessProtocolClient::connect_local_owner(&rig.host).await;
        rig.subscribe(&sid).await;
        rig.client
            .send_command(prompt(&sid, "retry", Some(value), None))
            .await
            .unwrap();
        wait_turn_end(&mut rig.client, &sid).await;
        {
            let c = rig.sample.calls();
            assert_eq!(c.resumes.len(), 1);
            assert_eq!(c.prompts.len(), 2);
            assert_eq!(
                c.prompts[1].turn_options.get(SHARED).map(String::as_str),
                (value != "base").then_some(value)
            );
        }
        rig.finish().await;
    }
}

#[tokio::test]
async fn dbnd_r1_disconnect_preserves_original_scope_for_the_first_retry() {
    let mut rig = Rig::with_scope(true, false, Some(Scope::Session)).await;
    let sid = rig.first().await;
    rig.subscribe(&sid).await;
    rig.sample.calls().reject = Some(Failure::new(DriverError::CapabilityUnsupported));
    assert_eq!(
        rig.update(&sid, patch("", "", &[(SHARED, "changed")]))
            .await,
        Err(UNSUPPORTED)
    );
    rig.hold_turn(&sid).await;
    let tx = rig.sample.calls().binding.held.take().unwrap();
    tx.send(api::HarnessStreamEvent::Failed {
        category: DriverError::InternalUnavailable,
        message: "connection closed".into(),
    })
    .await
    .unwrap();
    let failed = wait_turn_end(&mut rig.client, &sid).await;
    assert!(failed.item_key.ends_with(":error"));
    tokio::time::timeout(WAIT, tx.closed()).await.unwrap();
    for value in ["base", "changed"] {
        let blob = rig.stage(value).await;
        rejected(
            &mut rig.client,
            prompt(&sid, "wrong", Some(value), Some(blob.clone())),
            INVALID,
        )
        .await;
        assert!(rig.sample.calls().resumes.is_empty());
        assert_eq!(rig.sample.calls().binding.inputs.len(), 1);
        rig.release_unclaimed(&blob).await;
    }
    rig.host.shutdown().await;
    let calls = rig.sample.calls();
    assert_eq!(
        (
            calls.starts.len(),
            calls.closed,
            calls.negotiations,
            calls.cancelled
        ),
        (1, 0, 0, 0)
    );
}

#[tokio::test]
async fn dbnd_r1_cold_effort_denial_clears_candidates() {
    let mut rig = Rig::configured(
        true,
        false,
        Some(Scope::Turn),
        Some(api::Capability::Effort),
    )
    .await;
    let sid = rig.first().await;
    let sibling = rig.first().await;
    assert_eq!(rig.caps(&sid).supported_efforts, ["high"]);
    rig.host.app().unload_session(&sid).await;
    rig.subscribe(&sid).await;
    let mut watch = rig.observer().await;
    let revisions = Revisions::new(rig.host.app().session_hub());
    let mut cmd = prompt(&sid, "cold", None, None);
    if let CommandPayload::SessionPrompt(q) = &mut cmd {
        q.effort = Some("high".into());
    }
    rejected(&mut rig.client, cmd.clone(), UNSUPPORTED).await;
    let after = rig.check_reads(&sid, &mut watch).await;
    let revision = revisions.current();
    rejected(&mut rig.client, cmd, UNSUPPORTED).await;
    assert_eq!(revisions.current(), revision);
    assert!(rig.sample.calls().resumes.is_empty());
    assert!(rig.sample.calls().binding.inputs.is_empty());
    assert!(!after.supports_effort);
    assert!(after.supported_efforts.is_empty());
    assert!(rig.caps(&sibling).supports_effort);
    assert_eq!(rig.caps(&sibling).supported_efforts, ["high"]);
    assert_eq!(
        api::Driver::capabilities(&rig.sample).supported_efforts,
        ["high"]
    );
    drop(watch);
    rig.finish_with_probes(1).await;
}

#[tokio::test]
async fn dbnd_r1_fork_refusal_is_bound_to_the_original_cold_record() {
    for (reload, rebind, temporary) in [
        (false, false, false),
        (true, false, false),
        (false, true, false),
        (false, false, true),
    ] {
        let mut rig = Rig::configured(
            true,
            false,
            Some(Scope::Turn),
            Some(api::Capability::ForkLatest),
        )
        .await;
        let sid = rig.first().await;
        assert!(rig.caps(&sid).supports_fork);
        rig.host.app().unload_session(&sid).await;
        rig.subscribe(&sid).await;
        let mut watch = rig.observer().await;
        let mut updater = InProcessProtocolClient::connect_local_owner(&rig.host).await;
        let (started, barrier) = oneshot::channel();
        let (release, blocked) = oneshot::channel();
        rig.sample.calls().binding.fork_barrier = Some((started, blocked));
        let expected = if temporary {
            rig.sample.calls().binding.next_fork = Some(Err(DriverError::InternalUnavailable));
            ContractErrorCategory::InternalUnavailable
        } else {
            UNSUPPORTED
        };
        let cmd = CommandPayload::SessionFork(auriga_protocol::SessionForkParams {
            session_id: sid.clone(),
            use_worktree: Some(false),
            base_branch: None,
            new_branch: None,
        });
        let revisions = Revisions::new(rig.host.app().session_hub());
        let hub = rig.host.app().session_hub();
        let ((), prior) = tokio::join!(rejected(&mut rig.client, cmd.clone(), expected), async {
            tokio::time::timeout(WAIT, barrier).await.unwrap().unwrap();
            if reload {
                let CommandResponse::HarnessReloadEnv(result) = updater
                    .send_command(CommandPayload::HarnessReloadEnv(HarnessReloadEnvParams {
                        harness_id: Some(ID.into()),
                    }))
                    .await
                    .unwrap()
                else {
                    panic!("reload")
                };
                assert_eq!(result.reloaded_harness_ids, [ID]);
            }
            if rebind {
                hub.resume_session_only(&sid).await.unwrap();
            }
            let prior = revisions.current();
            release.send(()).unwrap();
            prior
        });
        assert_eq!(rig.sample.calls().binding.forks, 1);
        assert_eq!(rig.sample.calls().resumes.len(), usize::from(rebind));
        let unchanged = reload || rebind || temporary;
        assert_eq!(
            rig.caps(&sid).supports_fork,
            unchanged,
            "cold fork after replacement"
        );
        assert_eq!(revisions.current() == prior, unchanged);
        if unchanged {
            let mut fresh = InProcessProtocolClient::connect_local_owner(&rig.host).await;
            assert!(read_initial(&mut fresh, &sid).await.supports_fork);
            rig.sample.calls().binding.next_fork = Some(Ok("receipt:forked".into()));
            assert!(matches!(
                rig.client.send_command(cmd).await.unwrap(),
                CommandResponse::SessionFork(_)
            ));
            assert_eq!(rig.sample.calls().binding.forks, 2);
        } else {
            assert!(!rig.check_reads(&sid, &mut watch).await.supports_fork);
            let after = revisions.current();
            rejected(&mut rig.client, cmd, UNSUPPORTED).await;
            assert_eq!(rig.sample.calls().binding.forks, 1);
            assert_eq!(revisions.current(), after);
        }
        drop((watch, updater));
        rig.finish_with_probes(1 + usize::from(reload || rebind))
            .await;
    }
}

#[tokio::test]
async fn dbnd_r1_cold_effort_can_retry_after_temporary_failure() {
    let mut rig = Rig::configured(
        true,
        false,
        Some(Scope::Turn),
        Some(api::Capability::Effort),
    )
    .await;
    let sid = rig.first().await;
    rig.host.app().unload_session(&sid).await;
    rig.subscribe(&sid).await;
    let request = |effort: &str| {
        let mut cmd = prompt(&sid, "  original\n", None, None);
        if let CommandPayload::SessionPrompt(q) = &mut cmd {
            q.effort = Some(effort.into());
        }
        cmd
    };
    rejected(&mut rig.client, request(" "), INVALID).await;
    assert_eq!(rig.sample.calls().negotiations, 0);
    rig.sample.calls().binding.effort_answer = Some(Err(DriverError::InternalUnavailable));
    rejected(
        &mut rig.client,
        request("high"),
        ContractErrorCategory::InternalUnavailable,
    )
    .await;
    assert!(rig.caps(&sid).supports_effort);
    assert_eq!(rig.caps(&sid).supported_efforts, ["high"]);
    assert!(rig.sample.calls().resumes.is_empty());
    rig.sample.calls().binding.effort_answer = Some(Ok(Observation::Supported));
    rig.client.send_command(request("high")).await.unwrap();
    assert!(
        wait_turn_end(&mut rig.client, &sid)
            .await
            .item_key
            .ends_with(":turn_end")
    );
    {
        let calls = rig.sample.calls();
        assert_eq!(calls.resumes, ["receipt:1"]);
        assert_eq!(calls.prompts.len(), 1);
        assert_eq!(calls.prompts[0].effort.as_deref(), Some("high"));
        assert_eq!(calls.binding.inputs[0].0, "  original\n");
    }
    rig.finish_with_probes(2).await;
}

pub(super) fn configure(caps: &mut api::HarnessCapabilities, scope: Scope) {
    caps.supports_image_attachments = true;
    caps.supports_steer = true;
    let mut item = caps.option_descriptors[0].clone();
    item.key = SHARED.into();
    item.scope = scope;
    item.choices = ["base", "changed"]
        .map(|value| api::SessionOptionChoice {
            value: value.into(),
            label: value.into(),
            description: None,
        })
        .to_vec();
    let mut second = item.clone();
    second.scope = if scope == Scope::Turn {
        Scope::Session
    } else {
        Scope::Turn
    };
    caps.option_descriptors.extend([item, second]);
}

fn prompt(sid: &str, text: &str, value: Option<&str>, blob: Option<String>) -> CommandPayload {
    CommandPayload::SessionPrompt(SessionPromptParams {
        session_id: sid.into(),
        text: text.into(),
        attachment_blob_ids: blob.into_iter().collect(),
        effort: None,
        turn_options: value
            .map(|v| (SHARED.into(), v.into()))
            .into_iter()
            .collect(),
    })
}

fn external(
    rig: &Rig,
    text: Option<&str>,
    value: Option<&str>,
    blob: Option<String>,
) -> CommandPayload {
    CommandPayload::ExternalSessionPrompt(ExternalSessionPromptParams {
        harness_id: ID.into(),
        workspace_path: rig.workspace.clone(),
        native_session_id: NATIVE.into(),
        title: None,
        text: text.map(str::to_owned),
        attachment_blob_ids: blob.into_iter().collect(),
        effort: None,
        turn_options: value
            .map(|v| (SHARED.into(), v.into()))
            .into_iter()
            .collect(),
    })
}

fn steer(sid: &str, ids: Vec<String>) -> CommandPayload {
    CommandPayload::SessionSteer(SessionSteerParams {
        session_id: sid.into(),
        text: "append".into(),
        attachment_blob_ids: ids,
    })
}

impl Rig {
    fn caps(&self, sid: &str) -> HarnessCapabilities {
        let hub = self.host.app().session_hub();
        let snap = hub.session_configs()[sid].capabilities.clone().unwrap();
        assert!(
            hub.live_summaries()[sid].capabilities.as_ref() == Some(&snap),
            "live and persisted capability projections"
        );
        snap
    }

    async fn check_reads(
        &mut self,
        sid: &str,
        watch: &mut InProcessProtocolClient,
    ) -> HarnessCapabilities {
        let expected = self.caps(sid);
        assert!(
            self.client.read_summary(sid).await.capabilities == expected,
            "session list"
        );
        let deadline = Instant::now() + WAIT;
        while let Some(frame) = watch
            .next_frame(deadline.saturating_duration_since(Instant::now()))
            .await
        {
            if let ServerFrame::WatchUpdate {
                state: WatchState::SessionsSummary(rows),
                ..
            } = frame
                && rows
                    .iter()
                    .any(|row| row.session_id == sid && row.capabilities == expected)
            {
                return expected;
            }
            assert!(Instant::now() < deadline, "summary did not converge");
        }
        panic!("missing capability update")
    }

    async fn subscribe(&mut self, sid: &str) {
        let sub_id = format!("sub-{sid}");
        let first = self
            .client
            .subscribe_cursor_confirmed(&sub_id, sid, None)
            .await;
        assert!(
            !matches!(
                first,
                Some(
                    ServerFrame::SubscriptionRejected { .. }
                        | ServerFrame::SubscriptionClosed { .. }
                        | ServerFrame::Goodbye { .. }
                )
            ),
            "cursor subscription {sub_id} failed: {first:?}"
        );
    }

    async fn hold_turn(&mut self, sid: &str) {
        self.sample.calls().binding.next_turn = NextTurn::Hold;
        self.client
            .send_command(prompt(sid, "hold", None, None))
            .await
            .unwrap();
        let deadline = Instant::now() + WAIT;
        while let Some(frame) = self
            .client
            .next_frame(deadline.saturating_duration_since(Instant::now()))
            .await
        {
            if let ServerFrame::StreamDelta { frame, .. } = frame
                && frame.stream_id == sid
                && frame.delta.item_key.contains(":held-")
            {
                return;
            }
            assert!(Instant::now() < deadline, "missing active turn");
        }
        panic!("missing active turn")
    }

    async fn end_turn(&mut self, sid: &str) {
        let tx = self.sample.calls().binding.held.take().unwrap();
        tx.send(api::HarnessStreamEvent::TurnFinished {
            stop_reason: "end_turn".into(),
        })
        .await
        .unwrap();
        assert!(
            wait_turn_end(&mut self.client, sid)
                .await
                .item_key
                .ends_with(":turn_end")
        );
    }

    async fn stage(&self, name: &str) -> String {
        let grant = self
            .host
            .trust_gate()
            .admit_local(
                &HelloFrame::current(ClientKind::LocalWorkbench),
                &LocalPeerEvidence::InProcessChannel,
            )
            .unwrap();
        let id = format!("blob-binding-test-{name}");
        self.host
            .stage_ephemeral_blob_for_grant(
                &grant,
                id.clone(),
                "image/png".into(),
                b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDRsample".to_vec(),
                i64::MAX / 2,
            )
            .await
            .unwrap();
        id
    }

    fn attachment_state(&self, id: &str) -> (i64, i64) {
        let db = rusqlite::Connection::open_with_flags(
            self.tmp.sub("data").join("transcript.db"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        db.query_row(
                "SELECT is_ephemeral, (SELECT COUNT(*) FROM session_blob_refs WHERE blob_id = ?1) FROM blobs WHERE blob_id = ?1",
                [id], |row| Ok((row.get(0)?, row.get(1)?)),
            ).expect("attachment still present")
    }

    async fn release_unclaimed(&mut self, id: &str) {
        assert_eq!(self.attachment_state(id), (1, 0));
        self.client.blob_lease_release(id).await.unwrap();
    }

    async fn history(&mut self, sid: &str) -> Vec<String> {
        let before = {
            let c = self.sample.calls();
            (
                c.constructs,
                c.negotiations,
                c.starts.len(),
                c.resumes.len(),
            )
        };
        let CommandResponse::SessionHistoryPage(page) = self
            .client
            .send_command(CommandPayload::SessionHistoryPage(
                SessionHistoryPageParams {
                    session_id: sid.into(),
                    continuation: None,
                    recovery_id: None,
                    recovery_after_seq: None,
                    target_seq: None,
                    expanded_scopes: None,
                    generation: None,
                    subagent_session_id: None,
                    direction: None,
                    cursor_turn: None,
                    turns_per_page: Some(30),
                },
            ))
            .await
            .unwrap()
        else {
            panic!("history")
        };
        let c = self.sample.calls();
        assert_eq!(
            before,
            (
                c.constructs,
                c.negotiations,
                c.starts.len(),
                c.resumes.len()
            )
        );
        page.items
            .into_iter()
            .filter(|row| row.kind == TimelineItemKind::UserPrompt)
            .map(|row| row.text)
            .collect()
    }
}

async fn rejected(
    client: &mut InProcessProtocolClient,
    cmd: CommandPayload,
    expected: ContractErrorCategory,
) {
    let (category, _) = client
        .send_command(cmd)
        .await
        .expect_err("rejected before dispatch");
    assert_eq!(category, expected);
}

async fn validate_retries(rig: &mut Rig, sid: &str, scope: Scope, external_route: Option<bool>) {
    let (turn, session) = if scope == Scope::Turn {
        (UNSUPPORTED, INVALID)
    } else {
        (INVALID, UNSUPPORTED)
    };
    let calls_before = rig.sample.calls().sent.len();
    let mut serial = 0;
    for busy in [false, true] {
        if busy {
            rig.hold_turn(sid).await;
        }
        let prompt_count = rig.sample.calls().prompts.len();
        for value in ["base", "changed"] {
            assert_eq!(
                rig.update(sid, patch("", "", &[(SHARED, value)])).await,
                Err(session)
            );
            let routes = match external_route {
                None => vec![false],
                Some(first) => vec![!first, first],
            };
            for via_external in routes {
                for attach in [false, true] {
                    serial += 1;
                    let blob = if attach {
                        Some(rig.stage(&format!("retry-{serial}")).await)
                    } else {
                        None
                    };
                    let request = if via_external {
                        external(rig, Some("never-dispatch"), Some(value), blob.clone())
                    } else {
                        prompt(sid, "never-dispatch", Some(value), blob.clone())
                    };
                    rejected(&mut rig.client, request, turn).await;
                    if let Some(blob) = blob {
                        rig.release_unclaimed(&blob).await;
                    }
                    let row = rig.client.read_summary(sid).await;
                    assert_eq!(row.queued_inputs, 0);
                    assert_eq!(row.is_running, busy);
                    assert_eq!(rig.sample.calls().prompts.len(), prompt_count);
                }
            }
        }
        assert_eq!(
            rig.sample.calls().sent.len(),
            calls_before + usize::from(busy)
        );
        rig.update(sid, patch("", "", &[("other", "supported")]))
            .await
            .unwrap();
        if busy {
            let mut next = prompt(sid, "next", None, None);
            if let CommandPayload::SessionPrompt(q) = &mut next {
                q.turn_options.insert("once".into(), "selected".into());
            }
            rig.client.send_command(next).await.unwrap();
            assert_eq!(rig.client.read_summary(sid).await.queued_inputs, 1);
            rig.end_turn(sid).await;
            wait_turn_end(&mut rig.client, sid).await;
            assert_eq!(rig.sample.calls().prompts.len(), prompt_count + 1);
        }
    }
    let history = rig.history(sid).await;
    assert!(!history.iter().any(|text| text.contains("never-dispatch")));
    assert!(
        !rig.sample
            .calls()
            .binding
            .inputs
            .iter()
            .any(|(text, _)| text == "never-dispatch")
    );
}

async fn refuse_turn(rig: &mut Rig, sid: &str, cmd: CommandPayload, queued: bool) {
    if queued {
        rig.hold_turn(sid).await;
    }
    let before = rig.sample.calls().prompts.len();
    rig.sample.calls().binding.next_turn = NextTurn::Reject;
    if queued {
        for _ in 0..2 {
            rig.client
                .send_command_with_id("refuse-queued", cmd.clone())
                .await
                .unwrap();
        }
        assert_eq!(rig.client.read_summary(sid).await.queued_inputs, 1);
        rig.end_turn(sid).await;
        let terminal = wait_turn_end(&mut rig.client, sid).await;
        assert!(terminal.item_key.ends_with(":error"));
    } else {
        for _ in 0..2 {
            let (category, _) = rig
                .client
                .send_command_with_id("refuse-direct", cmd.clone())
                .await
                .expect_err("driver refusal");
            assert_eq!(category, UNSUPPORTED);
        }
    }
    assert_eq!(rig.sample.calls().prompts.len(), before + 1);
    assert_eq!(rig.client.read_summary(sid).await.queued_inputs, 0);
}

#[tokio::test]
async fn dbnd_007_008_original_scope_precedes_default_stripping_and_queue_admission() {
    for (scope, queued) in [
        (Scope::Session, false),
        (Scope::Turn, false),
        (Scope::Turn, true),
    ] {
        let mut rig = Rig::with_scope(true, false, Some(scope)).await;
        let sid = rig.first().await;
        rig.subscribe(&sid).await;
        let mut watch = rig.observer().await;
        let rejected_scope = if scope == Scope::Session {
            rejected(
                &mut rig.client,
                prompt(&sid, "wrong", Some("base"), None),
                INVALID,
            )
            .await;
            rig.sample.calls().reject = Some(Failure::new(DriverError::CapabilityUnsupported));
            assert_eq!(
                rig.update(&sid, patch("", "", &[(SHARED, "changed")]))
                    .await,
                Err(UNSUPPORTED)
            );
            SessionOptionScopeWire::Session
        } else {
            assert_eq!(
                rig.update(&sid, patch("", "", &[(SHARED, "base")])).await,
                Err(INVALID)
            );
            refuse_turn(
                &mut rig,
                &sid,
                prompt(&sid, "first", Some("changed"), None),
                queued,
            )
            .await;
            SessionOptionScopeWire::Turn
        };
        let current = rig.caps(&sid);
        let shared: Vec<_> = current
            .option_descriptors
            .iter()
            .filter(|d| d.key == SHARED)
            .collect();
        assert_eq!(shared.len(), 1);
        assert_ne!(shared[0].scope, rejected_scope);
        rig.check_reads(&sid, &mut watch).await;
        validate_retries(&mut rig, &sid, scope, None).await;
        drop(watch);
        rig.finish().await;
    }
}

#[tokio::test]
async fn dbnd_007_external_and_regular_prompts_share_one_denial() {
    for first_external in [true, false] {
        let mut rig = Rig::with_scope(true, false, Some(Scope::Turn)).await;
        rig.discover().await;
        let mut invalid = external(&rig, Some("bad"), Some("changed"), None);
        if let CommandPayload::ExternalSessionPrompt(ref mut q) = invalid {
            q.turn_options.insert("unknown-option".into(), "bad".into());
        }
        rejected(&mut rig.client, invalid, UNSUPPORTED).await;
        assert!(rig.sample.calls().resumes.is_empty());
        let register = external(&rig, None, None, None);
        let CommandResponse::ExternalSessionPrompt(opened) =
            rig.client.send_command(register).await.unwrap()
        else {
            panic!("external")
        };
        assert!(opened.newly_registered);
        let sid = opened.session_id;
        rig.subscribe(&sid).await;
        for via_external in [true, false] {
            let cmd = if via_external {
                external(&rig, Some("healthy"), Some("base"), None)
            } else {
                prompt(&sid, "healthy", Some("base"), None)
            };
            let result = rig.client.send_command(cmd).await.unwrap();
            if via_external {
                let CommandResponse::ExternalSessionPrompt(row) = result else {
                    panic!("external")
                };
                assert!(!row.newly_registered && row.session_id == sid);
            }
            wait_turn_end(&mut rig.client, &sid).await;
            assert!(
                rig.sample
                    .calls()
                    .prompts
                    .last()
                    .unwrap()
                    .turn_options
                    .is_empty()
            );
        }
        let cmd = if first_external {
            external(&rig, Some("first"), Some("changed"), None)
        } else {
            prompt(&sid, "first", Some("changed"), None)
        };
        refuse_turn(&mut rig, &sid, cmd, false).await;
        let catalog = rig.host.harness_adapter().capabilities(ID).await;
        assert!(catalog.option_descriptors.iter().any(|d| d.key == SHARED
            && d.scope == SessionOptionScopeWire::Turn
            && d.default_value.as_deref() == Some("base")));
        validate_retries(&mut rig, &sid, Scope::Turn, Some(first_external)).await;
        assert_eq!(rig.sample.calls().resumes.len(), 1);
        assert!(
            rig.host
                .control_store()
                .get_session(&sid)
                .unwrap()
                .is_some()
        );
        rig.finish().await;
    }
}

#[tokio::test]
async fn dbnd_007_external_preflight_and_new_registration_compensation() {
    let mut rig = Rig::with_scope(true, false, Some(Scope::Turn)).await;
    rig.discover().await;
    let workspace =
        auriga_platform::paths::canonicalize_workspace_path(Path::new(&rig.workspace)).unwrap();
    let workspace_id =
        auriga_node::test_support::session_hub::SessionHub::workspace_id_for_canonical(
            &workspace.to_string_lossy(),
        );
    let store = rig.host.control_store().clone();
    let lookup = || {
        store
            .find_session_by_native_id(&workspace_id, ID, NATIVE)
            .unwrap()
    };
    let revisions = Revisions::new(rig.host.app().session_hub());
    let before = revisions.current();
    for (text, key, value, expected) in [
        (Some("bad"), "bad key", "base", INVALID),
        (Some("bad"), KEY, "changed", INVALID),
        (Some("bad"), SHARED, "beyond", INVALID),
        (Some("bad"), "unavailable", "changed", UNSUPPORTED),
        (None, SHARED, "base", INVALID),
    ] {
        let mut invalid = external(&rig, text, None, None);
        if let CommandPayload::ExternalSessionPrompt(q) = &mut invalid {
            q.turn_options.insert(key.into(), value.into());
        }
        rejected(&mut rig.client, invalid, expected).await;
        assert!(lookup().is_none());
        assert!(rig.sample.calls().resumes.is_empty());
        assert_eq!(before, revisions.current());
    }
    let register = external(&rig, None, None, None);
    rig.sample.calls().binding.reject_resume = true;
    rejected(
        &mut rig.client,
        register.clone(),
        ContractErrorCategory::InternalUnavailable,
    )
    .await;
    assert!(lookup().is_none());
    assert_eq!(rig.sample.calls().resumes.len(), 1);
    let CommandResponse::ExternalSessionPrompt(opened) =
        rig.client.send_command(register).await.unwrap()
    else {
        panic!("external registration")
    };
    assert!(opened.newly_registered);
    assert_eq!(lookup().unwrap().session_id, opened.session_id);
    assert_eq!(rig.sample.calls().resumes.len(), 2);
    rig.finish().await;
}

#[tokio::test]
async fn dbnd_007_input_denials_are_local_and_published_after_real_dispatch() {
    for queued in [false, true] {
        for images in [false, true] {
            let mut rig = Rig::with_scope(true, false, Some(Scope::Turn)).await;
            let sid = rig.first().await;
            let sibling = rig.first().await;
            rig.subscribe(&sid).await;
            let mut watch = rig.observer().await;
            let before = rig.caps(&sid);
            let mut cmd = prompt(&sid, "first", None, None);
            if let CommandPayload::SessionPrompt(q) = &mut cmd {
                if images {
                    q.attachment_blob_ids.push(rig.stage("first").await);
                } else {
                    q.effort = Some("high".into());
                }
            }
            refuse_turn(&mut rig, &sid, cmd, queued).await;
            let mut expected = before.clone();
            if images {
                expected.supports_image_attachments = false;
            } else {
                expected.supports_effort = false;
                expected.supported_efforts.clear();
            }
            assert!(rig.caps(&sid) == expected, "target denial");
            assert!(rig.check_reads(&sid, &mut watch).await == expected, "watch");
            assert!(rig.caps(&sibling) == before, "sibling");
            let another = if images {
                Some(rig.stage("second").await)
            } else {
                None
            };
            let mut retry = prompt(&sid, "retry", None, another.clone());
            if !images && let CommandPayload::SessionPrompt(q) = &mut retry {
                q.effort = Some("high".into());
            }
            let count = rig.sample.calls().prompts.len();
            rejected(&mut rig.client, retry.clone(), UNSUPPORTED).await;
            assert_eq!(rig.sample.calls().prompts.len(), count);
            if let Some(id) = another {
                rig.release_unclaimed(&id).await;
            }
            if let CommandPayload::SessionPrompt(q) = &mut retry {
                q.session_id.clone_from(&sibling);
                if images {
                    q.attachment_blob_ids = vec![rig.stage("sibling").await];
                }
            }
            rig.client.send_command(retry).await.unwrap();
            assert_eq!(rig.sample.calls().prompts.len(), count + 1);
            drop(watch);
            rig.finish().await;
        }
    }
}

#[tokio::test]
async fn dbnd_008_active_config_refusals_publish_only_the_affected_dimension() {
    for request in [
        patch("custom", "", &[]),
        patch("", "plan", &[]),
        patch("", "", &[(KEY, "next")]),
    ] {
        let mut rig = Rig::with_scope(true, false, Some(Scope::Session)).await;
        let sid = rig.first().await;
        let other = rig.first().await;
        let sibling = rig.caps(&other);
        let catalog = rig.host.harness_adapter().capabilities(ID).await;
        let before = rig.live(&sid);
        let mut expected = rig.caps(&sid);
        if request.model.is_some() {
            expected.models.clear();
            expected.default_model = None;
        } else if request.permission_mode.is_some() {
            expected.permission_modes.clear();
            expected.default_permission_mode = None;
        } else {
            expected.option_descriptors.retain(|d| d.key != KEY);
        }
        let mut watch = rig.observer().await;
        let revisions = Revisions::new(rig.host.app().session_hub());
        rig.sample.calls().reject = Some(Failure::new(DriverError::CapabilityUnsupported));
        let rev = revisions.current();
        assert_eq!(rig.update(&sid, request.clone()).await, Err(UNSUPPORTED));
        assert!(
            rig.caps(&sid) == expected,
            "only rejected config capability changes"
        );
        assert_ne!(revisions.current(), rev);
        assert!(
            rig.check_reads(&sid, &mut watch).await == expected,
            "published capability"
        );
        assert!(
            rig.live(&sid) == before && rig.listed(&sid).await == before,
            "no fictitious configuration"
        );
        let rev = revisions.current();
        assert_eq!(rig.update(&sid, request.clone()).await, Err(UNSUPPORTED));
        assert_eq!(rev, revisions.current());
        assert_eq!(rig.sample.calls().sent.len(), 1);
        assert!(rig.caps(&other) == sibling, "sibling capabilities changed");
        assert!(
            rig.host.harness_adapter().capabilities(ID).await == catalog,
            "catalog changed"
        );
        rig.update(&other, request.clone()).await.unwrap();
        rig.host.app().unload_session(&sid).await;
        rig.open(&sid).await.unwrap();
        assert!(rig.caps(&sid) == sibling, "new binding");
        rig.update(&sid, request).await.unwrap();
        assert_eq!(rig.sample.calls().sent.len(), 3);
        drop(watch);
        rig.finish().await;
    }
}

#[tokio::test]
async fn dbnd_008_open_and_resume_project_handshake_model_refutation() {
    for state in [
        Observation::Unsupported,
        Observation::Unknown,
        Observation::Supported,
    ] {
        let mut rig = Rig::with_scope(true, false, Some(Scope::Turn)).await;
        let other = rig.first().await;
        let catalog = rig.host.harness_adapter().capabilities(ID).await;
        let baseline = rig.caps(&other);
        let mut raw = api::Driver::capabilities(&rig.sample);
        if state == Observation::Supported {
            raw.models.clear();
            raw.default_model = None;
        }
        rig.sample.calls().retained_model = Some(state);
        rig.sample.calls().opened_capabilities = Some(raw);
        let sid = rig.create(Patch::default()).await;
        rig.subscribe(&sid).await;
        for resume in [false, true] {
            if resume {
                rig.host.app().unload_session(&sid).await;
                rig.history(&sid).await;
                rig.client = InProcessProtocolClient::connect_local_owner(&rig.host).await;
                rig.subscribe(&sid).await;
            }
            let mut watch = InProcessProtocolClient::connect_local_owner(&rig.host).await;
            let initial = read_initial(&mut watch, &sid).await;
            let revisions = Revisions::new(rig.host.app().session_hub());
            let rev = revisions.current();
            rig.client
                .send_command(prompt(&sid, "model", None, None))
                .await
                .unwrap();
            wait_turn_end(&mut rig.client, &sid).await;
            let caps = rig.caps(&sid);
            if state != Observation::Unknown {
                assert!(caps.models.is_empty() && caps.default_model.is_none());
            }
            assert_eq!(
                rig.host.app().session_hub().session_configs()[&sid]
                    .observed_model
                    .as_deref(),
                Some("observed")
            );
            assert_ne!(revisions.current(), rev);
            if initial == caps {
                // 忙闲变化可能合并。同值时再读新连接的首帧，不能期待重复广播。
                let mut fresh = InProcessProtocolClient::connect_local_owner(&rig.host).await;
                assert!(
                    read_initial(&mut fresh, &sid).await == caps,
                    "current watch snapshot"
                );
                assert!(
                    rig.client.read_summary(&sid).await.capabilities == caps,
                    "model list"
                );
            } else {
                assert!(
                    rig.check_reads(&sid, &mut watch).await == caps,
                    "changed model publication"
                );
            }
            eprintln!(
                "DBND-008 model={state:?} resume={resume} capability_changed={}",
                initial != caps
            );
            let count = rig.sample.calls().sent.len();
            let result = rig.update(&sid, patch("custom", "", &[])).await;
            let supported = state == Observation::Supported;
            assert_eq!(result, if supported { Ok(()) } else { Err(UNSUPPORTED) });
            assert_eq!(
                rig.sample.calls().sent.len(),
                count + usize::from(supported)
            );
            assert!(
                rig.host.harness_adapter().capabilities(ID).await == catalog,
                "directory remains independent"
            );
            assert!(rig.caps(&other) == baseline, "other handshake");
        }
        assert_eq!(rig.sample.calls().resumes.len(), 1);
        rig.finish().await;
    }
}

async fn read_initial(client: &mut InProcessProtocolClient, sid: &str) -> HarnessCapabilities {
    let Some(ServerFrame::WatchUpdate {
        state: WatchState::SessionsSummary(rows),
        ..
    }) = client
        .subscribe_watch("models", WatchTopic::SessionsSummary)
        .await
    else {
        panic!("initial summary")
    };
    rows.into_iter()
        .find(|row| row.session_id == sid)
        .expect("model row")
        .capabilities
}

#[tokio::test]
async fn dbnd_007_late_steer_and_cold_negative_are_not_current_evidence() {
    for reload in [true, false] {
        let mut rig = Rig::with_scope(true, false, Some(Scope::Turn)).await;
        let sid = rig.first().await;
        rig.subscribe(&sid).await;
        rig.hold_turn(&sid).await;
        let mut watch = rig.observer().await;
        let adapter = rig.host.harness_adapter();
        let native = rig
            .host
            .control_store()
            .get_session(&sid)
            .unwrap()
            .unwrap()
            .native_session_id;
        let target = || {
            adapter
                .capabilities_for_binding(
                    HarnessLaunchSpec {
                        harness_id: ID.into(),
                        workspace_path: auriga_platform::paths::canonicalize_workspace_path(
                            Path::new(&rig.workspace),
                        )
                        .unwrap()
                        .to_string_lossy()
                        .into_owned(),
                        root_session_id: Some(sid.clone()),
                    },
                    native.as_deref(),
                )
                .unwrap()
        };
        let before = rig.caps(&sid);
        assert!(before.supports_steer && target().supports_steer);
        assert!(!adapter.capabilities(ID).await.supports_steer);
        let revisions = Revisions::new(rig.host.app().session_hub());
        let mut updater = InProcessProtocolClient::connect_local_owner(&rig.host).await;
        let (started, barrier) = oneshot::channel();
        let (release, blocked) = oneshot::channel();
        {
            let mut calls = rig.sample.calls();
            calls.binding.steer_barrier = Some((started, blocked));
            calls.binding.reject_steer = true;
        }
        let ((), rev) = tokio::join!(
            rejected(&mut rig.client, steer(&sid, vec![]), UNSUPPORTED),
            async {
                tokio::time::timeout(WAIT, barrier).await.unwrap().unwrap();
                if reload {
                    let CommandResponse::HarnessReloadEnv(result) = updater
                        .send_command(CommandPayload::HarnessReloadEnv(HarnessReloadEnvParams {
                            harness_id: Some(ID.into()),
                        }))
                        .await
                        .unwrap()
                    else {
                        panic!("reload")
                    };
                    assert_eq!(result.reloaded_harness_ids, [ID]);
                    assert!(!target().supports_steer);
                }
                let rev = revisions.current();
                release.send(()).unwrap();
                rev
            }
        );
        assert!(!target().supports_steer);
        assert_eq!(rig.sample.calls().binding.steers.len(), 1);
        assert_eq!(
            rig.caps(&sid).supports_steer,
            reload,
            "stale refusal must not narrow the node"
        );
        assert!(rig.client.read_summary(&sid).await.is_running);
        if reload {
            assert_eq!(revisions.current(), rev);
            assert!(rig.caps(&sid) == before, "late refusal");
            assert!(watch.next_frame(Duration::from_millis(100)).await.is_none());
        } else {
            assert_ne!(revisions.current(), rev);
            assert!(!rig.check_reads(&sid, &mut watch).await.supports_steer);
            rejected(&mut rig.client, steer(&sid, vec![]), UNSUPPORTED).await;
            assert_eq!(rig.sample.calls().binding.steers.len(), 1);
        }
        rig.end_turn(&sid).await;
        rig.host.app().unload_session(&sid).await;
        rig.open(&sid).await.unwrap();
        rig.client = InProcessProtocolClient::connect_local_owner(&rig.host).await;
        rig.subscribe(&sid).await;
        rig.hold_turn(&sid).await;
        rig.client.send_command(steer(&sid, vec![])).await.unwrap();
        rig.end_turn(&sid).await;
        let invoked = rig.sample.calls().binding.steers.clone();
        assert_eq!(invoked.len(), 2);
        assert_eq!(invoked[0].2, "turn-1");
        assert_eq!(invoked[1].2, "turn-2");
        drop((watch, updater));
        rig.finish().await;
    }
}

#[tokio::test]
async fn dbnd_007_combination_error_and_legacy_absence_preserve_the_live_session() {
    for declared in [true, false] {
        let mut rig = Rig::with_scope(declared, false, Some(Scope::Turn)).await;
        let sid = rig.first().await;
        rig.subscribe(&sid).await;
        rig.hold_turn(&sid).await;
        let before = rig.caps(&sid);
        let revisions = Revisions::new(rig.host.app().session_hub());
        let files = if declared {
            vec![rig.stage("steer").await]
        } else {
            vec![]
        };
        let rev = revisions.current();
        rig.sample.calls().binding.reject_steer = true;
        rejected(&mut rig.client, steer(&sid, files), UNSUPPORTED).await;
        assert!(rig.caps(&sid) == before, "no scoped refusal");
        assert_eq!(revisions.current(), rev);
        rig.client.send_command(steer(&sid, vec![])).await.unwrap();
        assert_eq!(rig.sample.calls().binding.steers.len(), 2);
        rig.end_turn(&sid).await;
        rig.finish().await;
    }
}
