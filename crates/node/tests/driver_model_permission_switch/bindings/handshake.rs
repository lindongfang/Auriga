//! DBND-007、008。预检、握手、执行登记和驱动实收分别取证。
use super::*;

#[path = "dispatch.rs"]
mod dispatch;
use api::{Capability as C, CapabilityDeclaration as D, TurnPromptOptions as Turn};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Route {
    Create,
    Resume,
    Hot,
    External,
    Register,
}

impl Route {
    async fn prepare(self, rig: &mut Rig) -> Option<String> {
        match self {
            Self::Create | Self::Register => {
                rig.discover().await;
                if self == Self::Register {
                    return None;
                }
                let sid = rig.create(Patch::default()).await;
                rig.subscribe(&sid).await;
                Some(sid)
            }
            Self::Hot => {
                let sid = rig.first().await;
                rig.subscribe(&sid).await;
                Some(sid)
            }
            Self::Resume | Self::External => {
                let original = api::Driver::capabilities(&rig.sample);
                Some(cold(rig, original).await.0)
            }
        }
    }

    fn command(
        self,
        rig: &Rig,
        sid: Option<&str>,
        blob: Option<&str>,
        options: Turn,
    ) -> CommandPayload {
        let blob = blob.map(str::to_owned);
        let mut cmd = match self {
            Self::External => external_first(rig, TEXT, "base", blob),
            Self::Register => external(rig, Some(TEXT), None, blob),
            _ => prompt(sid.unwrap(), TEXT, None, blob),
        };
        match &mut cmd {
            CommandPayload::SessionPrompt(q) => {
                q.effort = options.effort;
                q.turn_options = options.turn_options;
            }
            CommandPayload::ExternalSessionPrompt(q) => {
                q.effort = options.effort;
                q.turn_options = options.turn_options;
            }
            _ => unreachable!(),
        }
        cmd
    }
}

fn options(effort: Option<&str>, pair: Option<(&str, &str)>) -> Turn {
    Turn {
        effort: effort.map(str::to_owned),
        turn_options: pair
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect(),
    }
}

fn mapping(rig: &Rig, native: &str) -> Option<String> {
    let workspace =
        auriga_platform::paths::canonicalize_workspace_path(Path::new(&rig.workspace)).unwrap();
    let wid = auriga_node::test_support::session_hub::SessionHub::workspace_id_for_canonical(
        &workspace.to_string_lossy(),
    );
    rig.host
        .control_store()
        .find_session_by_native_id(&wid, ID, native)
        .unwrap()
        .map(|row| row.session_id)
}

// 控制库由写线程独占。通过受控端口读取本轮登记，运行序号另由紧随的发言验证。
fn assert_no_admission(rig: &Rig) {
    for sid in rig.host.app().session_hub().session_configs().keys() {
        assert!(!rig.host.control_store().recovery_pending(sid));
    }
}

async fn registration(rig: &mut Rig, response: CommandResponse) -> String {
    let CommandResponse::ExternalSessionPrompt(result) = response else {
        panic!("registration")
    };
    assert!(result.newly_registered && result.run_id.is_some());
    let sid = result.session_id;
    assert_eq!(mapping(rig, NATIVE).as_ref(), Some(&sid));
    tokio::time::timeout(WAIT, async {
        while rig.client.read_summary(&sid).await.is_running {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("new external prompt ended");
    rig.subscribe(&sid).await;
    sid
}

async fn plain(rig: &mut Rig, sid: &str, seq: usize) {
    let before = attempts(rig);
    let response = rig
        .client
        .send_command(prompt(sid, TEXT, None, None))
        .await
        .unwrap();
    let CommandResponse::SessionPrompt(result) = response else {
        panic!("ordinary prompt")
    };
    assert_eq!(result.session_id, sid);
    assert_eq!(result.run_id, format!("run_{sid}_{seq}"));
    wait_retry(rig, sid).await;
    assert_eq!(attempts(rig), (before.0, before.1, before.2, before.3 + 1));
    let c = rig.sample.calls();
    assert!(
        c.prompts.last() == Some(&Turn::default()),
        "plain turn inherited options"
    );
    assert!(
        c.binding.inputs.last() == Some(&(TEXT.into(), vec![])),
        "plain body or attachment"
    );
}

// 如果首次登记在本地被拒，原映射和驱动都不能遗留，再次登记须仍是首次。
async fn check_prompt(
    rig: &mut Rig,
    route: Route,
    sid: Option<String>,
    blob: &str,
    cmd: CommandPayload,
    expected: Result<Turn, ContractErrorCategory>,
) -> String {
    assert_eq!(rig.attachment_state(blob), (1, 0));
    assert_no_admission(rig);
    if route == Route::External {
        assert_eq!(mapping(rig, "receipt:1"), sid);
    }
    assert!(mapping(rig, NATIVE).is_none());
    let before = attempts(rig);
    let result = rig.client.send_command(cmd).await;
    let accepted = expected.is_ok();
    assert_eq!(
        result.as_ref().err().map(|e| e.0),
        expected.as_ref().err().copied(),
        "{route:?}"
    );
    let mut current = sid;
    if let Ok(response) = result {
        if route == Route::Register {
            current = Some(registration(rig, response).await);
        } else {
            let id = current.as_deref().unwrap();
            match response {
                CommandResponse::SessionPrompt(r) => {
                    assert_ne!(route, Route::External);
                    assert_eq!(r.session_id, id);
                }
                CommandResponse::ExternalSessionPrompt(r) => {
                    assert_eq!(route, Route::External);
                    assert!(!r.newly_registered);
                    assert_eq!(r.session_id, id);
                }
                _ => panic!("prompt response"),
            }
            wait_retry(rig, id).await;
        }
        assert_eq!(rig.attachment_state(blob), (0, 1));
    } else {
        assert_no_admission(rig);
        rig.release_unclaimed(blob).await;
    }
    let after = attempts(rig);
    assert_eq!(after.0, before.0 + usize::from(route == Route::Create));
    assert_eq!(
        after.1,
        before.1
            + usize::from(matches!(
                route,
                Route::External | Route::Register | Route::Resume
            ))
    );
    assert_eq!(after.3, usize::from(accepted));
    {
        let calls = rig.sample.calls();
        if let Ok(turn) = expected {
            assert!(calls.prompts == [turn], "initial turn options");
            assert!(
                calls.binding.inputs == [(TEXT.into(), vec![blob.into()])],
                "first body or attachment"
            );
        } else {
            assert!(calls.binding.inputs.is_empty());
        }
    }
    if route == Route::External {
        assert_eq!(mapping(rig, "receipt:1"), current);
    }
    let id = if let Some(id) = current {
        let history = rig.history(&id).await;
        assert_eq!(history.len(), usize::from(accepted));
        assert!(history.iter().all(|s| s == TEXT));
        id
    } else {
        assert!(mapping(rig, NATIVE).is_none());
        let retry = external(rig, Some(TEXT), None, None);
        let response = rig.client.send_command(retry).await.unwrap();
        let id = registration(rig, response).await;
        assert_eq!(attempts(rig), (after.0, after.1 + 1, after.2, 1));
        assert!(rig.history(&id).await == [TEXT], "registered retry history");
        assert!(
            rig.sample.calls().prompts == [Turn::default()],
            "registration inherited turn options"
        );
        id
    };
    let caps = rig.caps(&id);
    expect_state(rig, &id, &caps, &Patch::default()).await;
    plain(
        rig,
        &id,
        1 + usize::from(accepted || route == Route::Register),
    )
    .await;
    id
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EffortSource {
    Saved,
    Catalog,
    Fixed,
}

async fn rebind_effort(
    source: EffortSource,
    prior: bool,
    route: Route,
    key: bool,
    next: Option<&str>,
) {
    let fixed = source == EffortSource::Fixed;
    let mut rig = Rig::with_scope(fixed, false, Some(Scope::Turn)).await;
    let mut original = api::Driver::capabilities(&rig.sample);
    assert_eq!(original.supported_efforts, ["high"]);
    let effort = if source == EffortSource::Catalog {
        "high"
    } else {
        "low"
    };
    original.option_descriptors.clear();
    original.supports_effort = source != EffortSource::Catalog;
    original.supported_efforts = original
        .supports_effort
        .then(|| "low".into())
        .into_iter()
        .collect();
    original.models = vec!["custom".into()];
    original.default_model = Some("custom".into());
    original.supports_steer = false;
    let (sid, saved) = cold(&mut rig, original).await;
    let blob = rig.stage("rebind").await;
    if prior {
        let invalid = prompt(&sid, "check", Some("outside"), Some(blob.clone()));
        rejected(&mut rig.client, invalid, INVALID).await;
    }
    expect_state(&mut rig, &sid, &saved, &Patch::default()).await;
    assert_eq!(attempts(&rig), (1, 0, 0, 0));
    let mut second = api::Driver::capabilities(&rig.sample);
    second.supports_effort = next.is_some();
    second.supported_efforts = next.map(str::to_owned).into_iter().collect();
    rig.sample.calls().opened_capabilities = Some(second);
    let input = options(Some(effort), key.then_some((SHARED, "changed")));
    let cmd = route.command(&rig, Some(&sid), Some(&blob), input.clone());
    let enabled = fixed || next.is_some();
    let expected = if !enabled {
        Err(UNSUPPORTED)
    } else if next.is_some_and(|v| v != effort) {
        Err(INVALID)
    } else {
        Ok(input)
    };
    let sid = check_prompt(&mut rig, route, Some(sid), &blob, cmd, expected).await;
    let caps = rig.caps(&sid);
    assert_eq!(caps.supports_effort, enabled);
    assert!(caps.supported_efforts.iter().map(String::as_str).eq(next));
    assert_eq!(rig.sample.calls().resumes, ["receipt:1"]);
    assert!(rig.sample.calls().sent.is_empty());
    rig.finish().await;
}

#[tokio::test]
async fn dbnd_007_rebind_checks_current_effort_before_admission() {
    for source in [
        EffortSource::Saved,
        EffortSource::Catalog,
        EffortSource::Fixed,
    ] {
        for prior in [false, true] {
            for route in [Route::Resume, Route::External] {
                for key in [false, true] {
                    for next in [Some("low"), Some("high"), None] {
                        rebind_effort(source, prior, route, key, next).await;
                    }
                }
            }
        }
    }
}

fn review(sid: &str) -> CommandPayload {
    CommandPayload::SessionReview(SessionReviewParams {
        session_id: sid.into(),
        target: ReviewTargetWire::UncommittedChanges,
    })
}

#[tokio::test]
async fn dbnd_007_review_uses_current_handshake_even_when_driver_would_also_reject() {
    for (saved, catalog) in [(true, false), (false, true), (false, false)] {
        for enabled in [false, true] {
            for accepts in [false, true] {
                let mut rig = Rig::with_scope(false, false, Some(Scope::Turn)).await;
                let mut current = api::Driver::capabilities(&rig.sample);
                current.supports_review = catalog;
                assert!(rig.sample.catalog.set(current.clone()).is_ok());
                let mut original = current.clone();
                original.supports_review = saved;
                let (sid, _) = cold(&mut rig, original).await;
                current.supports_review = enabled;
                rig.sample.calls().opened_capabilities = Some(current);
                rig.sample.calls().review_turn = accepts.then_some("review-1");
                assert_no_admission(&rig);
                let result = rig.client.send_command(review(&sid)).await;
                if enabled && accepts {
                    let CommandResponse::SessionReview(reply) = result.unwrap() else {
                        panic!("review")
                    };
                    assert_eq!(reply.run_id, format!("rev_{sid}_1"));
                    let end = wait_turn_end(&mut rig.client, &sid).await;
                    assert!(end.item_key.ends_with(":turn_end"));
                } else {
                    assert_eq!(result.unwrap_err().0, UNSUPPORTED);
                }
                let row = rig.client.read_summary(&sid).await;
                assert!(!row.is_running);
                assert_eq!(
                    rig.history(&sid).await.len(),
                    usize::from(enabled && accepts)
                );
                assert_eq!(attempts(&rig), (1, 1, 0, 0));
                assert_eq!(rig.sample.calls().binding.reviews, usize::from(enabled));
                assert_eq!(rig.sample.calls().resumes, ["receipt:1"]);
                let caps = rig.caps(&sid);
                expect_state(&mut rig, &sid, &caps, &Patch::default()).await;
                if !enabled {
                    assert!(!caps.supports_review);
                    assert_no_admission(&rig);
                    plain(&mut rig, &sid, 1).await;
                }
                rig.finish().await;
            }
        }
    }
}

#[tokio::test]
async fn dbnd_007_review_does_not_open_twice_or_enter_a_busy_session() {
    for route in [Route::Create, Route::Resume, Route::Hot] {
        let mut rig = Rig::with_scope(false, false, Some(Scope::Turn)).await;
        let mut current = api::Driver::capabilities(&rig.sample);
        current.supports_review = true;
        assert!(rig.sample.catalog.set(current).is_ok());
        let sid = route.prepare(&mut rig).await.unwrap();
        rig.sample.calls().review_turn = Some("review-1");
        if route == Route::Resume {
            rig.sample.calls().binding.reject_resume = true;
            rejected(
                &mut rig.client,
                review(&sid),
                ContractErrorCategory::InternalUnavailable,
            )
            .await;
            assert_no_admission(&rig);
            assert_eq!(attempts(&rig), (1, 1, 0, 0));
            assert_eq!(rig.sample.calls().binding.reviews, 0);
        }
        let result = rig.client.send_command(review(&sid)).await.unwrap();
        let CommandResponse::SessionReview(reply) = result else {
            panic!("review")
        };
        assert_eq!(reply.run_id, format!("rev_{sid}_1"));
        wait_turn_end(&mut rig.client, &sid).await;
        assert_eq!(
            attempts(&rig),
            (
                1 + usize::from(route == Route::Create),
                2 * usize::from(route == Route::Resume),
                0,
                0
            )
        );
        rig.hold_turn(&sid).await;
        let before = attempts(&rig);
        rejected(&mut rig.client, review(&sid), INVALID).await;
        assert_eq!(attempts(&rig), before);
        assert_eq!(rig.sample.calls().binding.reviews, 1);
        rig.end_turn(&sid).await;
        rig.finish().await;
    }
}

#[tokio::test]
async fn dbnd_007_008_first_effort_and_staged_settings_survive_retry() {
    for (route, retry) in [
        (Route::Create, false),
        (Route::Register, false),
        (Route::Resume, false),
        (Route::Resume, true),
    ] {
        for key in [false, true] {
            for supported in [false, true] {
                let mut rig = Rig::with_scope(false, false, Some(Scope::Turn)).await;
                let sid = route.prepare(&mut rig).await;
                let staged = route == Route::Resume;
                if staged {
                    apply_edit(&mut rig, sid.as_deref().unwrap(), Edit::Model).await;
                }
                assert_eq!(attempts(&rig), (1, 0, 0, 0));
                let mut second = api::Driver::capabilities(&rig.sample);
                let allowed = if supported { "high" } else { "low" };
                second.supported_efforts = vec![allowed.into()];
                rig.sample.calls().opened_capabilities = Some(second);
                let blob = rig.stage("first").await;
                let cmd = route.command(
                    &rig,
                    sid.as_deref(),
                    Some(&blob),
                    options(Some(" high "), key.then_some((SHARED, "base"))),
                );
                if retry {
                    rig.sample.calls().binding.reject_resume = true;
                    rejected(
                        &mut rig.client,
                        cmd.clone(),
                        ContractErrorCategory::InternalUnavailable,
                    )
                    .await;
                    let id = sid.as_ref().unwrap();
                    assert_eq!(attempts(&rig), (1, 1, 0, 0));
                    assert!(rig.history(id).await.is_empty());
                    assert_eq!(
                        rig.host.app().session_hub().session_configs()[id]
                            .pending_override_model
                            .as_deref(),
                        Some("custom")
                    );
                }
                let expected = if supported {
                    Ok(options(Some("high"), None))
                } else {
                    Err(INVALID)
                };
                let id = check_prompt(&mut rig, route, sid, &blob, cmd, expected).await;
                assert_eq!(rig.caps(&id).supported_efforts, [allowed]);
                if staged {
                    let saved = rig.host.app().session_hub().session_configs()[&id].clone();
                    assert_eq!(
                        rig.sample.calls().resumes,
                        vec!["receipt:1"; 1 + usize::from(retry)]
                    );
                    assert!(
                        rig.sample.calls().sent == [patch("custom", "", &[])],
                        "staged model delivery"
                    );
                    assert!(saved.pending_override_model.is_none());
                    assert_eq!(saved.observed_model.as_deref(), Some("custom"));
                    assert_eq!(rig.listed(&id).await.model.as_deref(), Some("custom"));
                } else {
                    assert!(rig.sample.calls().sent.is_empty());
                }
                rig.finish().await;
            }
        }
    }
}

#[tokio::test]
async fn dbnd_007_image_admission_precedes_claim_history_and_external_rollback() {
    for (declared, reported) in [
        (D::Unsupported, false),
        (D::Negotiated, false),
        (D::Fixed, false),
        (D::Negotiated, true),
    ] {
        for route in [
            Route::Create,
            Route::Resume,
            Route::Hot,
            Route::External,
            Route::Register,
        ] {
            for (key, effort) in [
                (None, None),
                (Some("base"), None),
                (Some("changed"), None),
                (None, Some("high")),
            ] {
                let mut rig = match declared {
                    D::Unsupported => Rig::new(true, false).await,
                    D::Fixed => Rig::with_scope(true, false, Some(Scope::Turn)).await,
                    D::Negotiated => {
                        Rig::configured(true, false, Some(Scope::Turn), Some(C::Images)).await
                    }
                };
                let decl = api::DriverFactory::capability_declarations(&rig.sample).unwrap();
                assert_eq!(decl.get(C::Images), declared);
                let mut caps = api::Driver::capabilities(&rig.sample);
                caps.supports_image_attachments = reported;
                if route == Route::Hot {
                    rig.sample.calls().opened_capabilities = Some(caps.clone());
                }
                let sid = route.prepare(&mut rig).await;
                rig.sample.calls().opened_capabilities = Some(caps);
                let blob = rig.stage("image").await;
                let input = options(effort, key.map(|v| ("once", v)));
                let cmd = route.command(&rig, sid.as_deref(), Some(&blob), input);
                let enabled = declared == D::Fixed || reported;
                let expected = if enabled {
                    Ok(options(
                        effort,
                        key.filter(|v| *v != "base").map(|v| ("once", v)),
                    ))
                } else {
                    Err(UNSUPPORTED)
                };
                let id = check_prompt(&mut rig, route, sid, &blob, cmd, expected).await;
                assert_eq!(rig.caps(&id).supports_image_attachments, enabled);
                assert!(rig.sample.calls().sent.is_empty());
                rig.finish().await;
            }
        }
    }
}

#[tokio::test]
async fn dbnd_007_effort_and_turn_option_each_gate_the_first_and_queued_inputs() {
    for reverse in [false, true] {
        for allowed in [false, true] {
            let mut rig = Rig::with_scope(false, false, Some(Scope::Turn)).await;
            let sid = Route::Resume.prepare(&mut rig).await.unwrap();
            for effort in ["  ", "low"] {
                let blob = rig
                    .stage(if effort == "low" { "outside" } else { "empty" })
                    .await;
                let cmd = with_effort(prompt(&sid, TEXT, None, Some(blob.clone())), effort);
                unchanged_rejection(&mut rig, &sid, cmd, &blob).await;
            }
            let mut next = api::Driver::capabilities(&rig.sample);
            if reverse {
                next.option_descriptors.reverse();
            }
            for d in &mut next.option_descriptors {
                if d.key == SHARED {
                    d.default_value = Some("changed".into());
                }
            }
            next.supported_efforts = vec![if allowed { "high" } else { "low" }.into()];
            rig.sample.calls().opened_capabilities = Some(next);
            let blob = rig.stage("two").await;
            let cmd = with_effort(
                prompt(&sid, TEXT, Some("changed"), Some(blob.clone())),
                "high",
            );
            let expected = if reverse || !allowed {
                Err(INVALID)
            } else {
                Ok(options(Some("high"), None))
            };
            let sid = check_prompt(&mut rig, Route::Resume, Some(sid), &blob, cmd, expected).await;
            assert_eq!(rig.sample.calls().resumes, ["receipt:1"]);
            rig.hold_turn(&sid).await;
            let before = attempts(&rig);
            let effort = if allowed { "low" } else { "high" };
            let cmd = with_effort(prompt(&sid, TEXT, None, None), effort);
            rejected(&mut rig.client, cmd, INVALID).await;
            assert_eq!(rig.client.read_summary(&sid).await.queued_inputs, 0);
            let valid = if allowed { "high" } else { "low" };
            let cmd = with_effort(prompt(&sid, TEXT, None, None), valid);
            rig.client.send_command(cmd).await.unwrap();
            assert_eq!(rig.client.read_summary(&sid).await.queued_inputs, 1);
            assert_eq!(attempts(&rig), before);
            rig.end_turn(&sid).await;
            wait_retry(&mut rig, &sid).await;
            assert!(
                rig.sample.calls().prompts.last() == Some(&options(Some(valid), None)),
                "busy queue lost effort"
            );
            rig.finish().await;
        }
    }
}

#[tokio::test]
async fn dbnd_007_unknown_legacy_support_and_wrong_scope_keep_precheck_order() {
    for wrong in [false, true] {
        let scope = if wrong { Scope::Session } else { Scope::Turn };
        let mut rig = Rig::with_scope(false, false, Some(scope)).await;
        let mut catalog = api::Driver::capabilities(&rig.sample);
        catalog.supports_effort = false;
        catalog.supported_efforts.clear();
        assert!(rig.sample.catalog.set(catalog.clone()).is_ok());
        let (sid, _) = cold(&mut rig, catalog.clone()).await;
        catalog.supports_effort = true;
        rig.sample.calls().opened_capabilities = Some(catalog);
        if wrong {
            let blob = rig.stage("scope").await;
            let cmd = with_effort(prompt(&sid, TEXT, Some("base"), Some(blob.clone())), "high");
            unchanged_rejection(&mut rig, &sid, cmd, &blob).await;
        }
        let cmd = with_effort(prompt(&sid, TEXT, None, None), " high ");
        rig.client.send_command(cmd).await.unwrap();
        wait_retry(&mut rig, &sid).await;
        assert!(
            rig.sample.calls().prompts == [options(Some("high"), None)],
            "open with unspecified candidates"
        );
        assert_eq!(attempts(&rig), (1, 1, 0, 1));
        plain(&mut rig, &sid, 2).await;
        rig.finish().await;
    }
}

#[tokio::test]
async fn dbnd_007_absent_legacy_image_evidence_is_not_a_binding_denial() {
    for refuse in [false, true] {
        let mut rig = Rig::new(false, false).await;
        let sid = Route::Resume.prepare(&mut rig).await.unwrap();
        assert!(!rig.caps(&sid).supports_image_attachments);
        let blob = rig.stage("legacy").await;
        let cmd = prompt(&sid, TEXT, None, Some(blob.clone()));
        if refuse {
            refuse_turn(&mut rig, &sid, cmd, false).await;
        } else {
            delivered(&mut rig, &sid, cmd, blob.clone(), Turn::default()).await;
        }
        assert_eq!(attempts(&rig), (1, 1, 0, 1));
        assert!(
            rig.sample.calls().binding.inputs == [(TEXT.into(), vec![blob])],
            "legacy attachment delivery"
        );
        rig.finish().await;
    }
}

struct DelayedAnchorRead {
    target_sid: String,
    inner: auriga_node::test_support::HostSnapshotReadAdapter,
    gate: Mutex<Option<(oneshot::Sender<()>, std::sync::mpsc::Receiver<()>)>>,
}

impl auriga_node::test_support::snapshot::SnapshotReadSource for DelayedAnchorRead {
    fn query_history_page(
        &self,
        root_session_id: &str,
        generation: Option<auriga_protocol::TimelineGeneration>,
        subagent_session_id: Option<&str>,
        direction: auriga_protocol::TurnPageDirectionWire,
        cursor_turn: Option<u32>,
        turns_per_page: u16,
    ) -> Result<auriga_protocol::SessionHistoryPageResult, ContractErrorCategory> {
        self.inner.query_history_page(
            root_session_id,
            generation,
            subagent_session_id,
            direction,
            cursor_turn,
            turns_per_page,
        )
    }

    fn list_subagents(
        &self,
        root_session_id: &str,
        generation: Option<auriga_protocol::TimelineGeneration>,
        parent_session_id: Option<&str>,
    ) -> Result<auriga_protocol::SessionSubagentsListResult, ContractErrorCategory> {
        self.inner
            .list_subagents(root_session_id, generation, parent_session_id)
    }

    fn list_turn_anchors(
        &self,
        root_session_id: &str,
        generation: auriga_protocol::TimelineGeneration,
    ) -> Result<Vec<(u32, String)>, ContractErrorCategory> {
        if root_session_id == self.target_sid
            && let Some((entered, release)) = self.gate.lock().unwrap().take()
        {
            let _ = entered.send(());
            let _ = release.recv_timeout(WAIT);
        }
        self.inner.list_turn_anchors(root_session_id, generation)
    }
}

#[tokio::test]
async fn dbnd_007_rebind_cold_resubscribe_waits_for_slow_recovery_before_reading_live_summary() {
    let mut rig = Rig::with_scope(false, false, Some(Scope::Turn)).await;
    let mut original = api::Driver::capabilities(&rig.sample);
    original.option_descriptors.clear();
    original.supports_effort = true;
    original.supported_efforts = vec!["low".into()];
    rig.sample.calls().opened_capabilities = Some(original);

    let sid = rig.first().await;
    let saved = rig.caps(&sid);
    let events = rig.sample.calls().binding.events.clone();
    rig.host.app().unload_session(&sid).await;
    tokio::time::timeout(WAIT, async {
        while events.strong_count() != 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("old driver handle was released");

    let hub = rig.host.app().session_hub().clone();
    assert!(hub.session_configs().contains_key(&sid));
    assert!(!hub.live_summaries().contains_key(&sid));
    assert_eq!(hub.active_session_count().await, 0);

    let (entered_tx, entered_rx) = oneshot::channel();
    let (release_tx, release_rx) = std::sync::mpsc::sync_channel(1);
    let inner = auriga_node::test_support::HostSnapshotReadAdapter::new(Arc::clone(
        rig.host.transcript_store().expect("transcript store"),
    ));
    hub.set_snapshot_read(Arc::new(DelayedAnchorRead {
        target_sid: sid.clone(),
        inner,
        gate: Mutex::new(Some((entered_tx, release_rx))),
    }));

    rig.client = InProcessProtocolClient::connect_local_owner(&rig.host).await;
    let before_attempts = attempts(&rig);
    let sid_for_gate = sid.clone();
    let hub_for_gate = Arc::clone(&hub);

    let (live_caps, ()) = tokio::join!(
        async {
            rig.subscribe(&sid).await;
            rig.caps(&sid)
        },
        async move {
            tokio::time::timeout(WAIT, entered_rx)
                .await
                .expect("slow cold recovery entered list_turn_anchors")
                .expect("entered channel intact");
            // 显式跨过 subscribe_cursor 原 80ms 观察窗口，模拟高负载下冷恢复慢于 80ms。
            tokio::time::sleep(Duration::from_millis(160)).await;
            assert!(!hub_for_gate.live_summaries().contains_key(&sid_for_gate));
            let _ = release_tx.send(());
        }
    );

    assert!(
        live_caps == saved,
        "live capability snapshot after slow resubscribe"
    );
    assert_eq!(attempts(&rig), before_attempts);
    expect_state(&mut rig, &sid, &saved, &Patch::default()).await;

    // 继续验证真实重绑握手能力校验与拒绝路径未受影响。
    let mut second = api::Driver::capabilities(&rig.sample);
    second.supports_effort = true;
    second.supported_efforts = vec!["high".into()];
    rig.sample.calls().opened_capabilities = Some(second);
    let blob = rig.stage("slow-rebind").await;
    let cmd = Route::Resume.command(&rig, Some(&sid), Some(&blob), options(Some("low"), None));
    let sid = check_prompt(&mut rig, Route::Resume, Some(sid), &blob, cmd, Err(INVALID)).await;
    assert_eq!(rig.caps(&sid).supported_efforts, ["high"]);
    assert_eq!(rig.sample.calls().resumes, ["receipt:1"]);
    rig.finish().await;
}
