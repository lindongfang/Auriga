//! 目录与握手的首项顺序故意不同，分别检验已保存快照和下一条实际请求。
use super::*;
use auriga_protocol::{ReviewTargetWire, SessionReviewParams};

#[path = "handshake.rs"]
mod handshake;
#[path = "initial.rs"]
mod initial;

const TEXT: &str = "  retry\n";
const VALUES: [&str; 2] = ["base", "changed"];

fn catalog_reads(rig: &Rig) -> usize {
    rig.sample
        .catalog_reads
        .load(std::sync::atomic::Ordering::Relaxed)
}

async fn expect_state(rig: &mut Rig, sid: &str, caps: &HarnessCapabilities, pending: &Patch) {
    let saved = rig.host.app().session_hub().session_configs()[sid].clone();
    let queued = Patch {
        model: saved.pending_override_model.clone(),
        permission_mode: saved.pending_override_permission_mode.clone(),
        session_options: saved.pending_override_session_options.clone(),
    };
    assert!(queued == *pending, "pending configuration");
    assert!(
        rig.retained(sid) == Patch::default(),
        "unexpected retained setting"
    );
    assert!(rig.caps(sid) == *caps, "snapshot and live candidates");
    let listed = rig.client.read_summary(sid).await;
    assert!(listed.capabilities == *caps, "listed candidates");
    assert_eq!(listed.queued_inputs, 0);
    let mut observer = InProcessProtocolClient::connect_local_owner(&rig.host).await;
    assert!(
        read_initial(&mut observer, sid).await == *caps,
        "subscription candidates"
    );
    assert!(
        rig.listed(sid).await == rig.live(sid),
        "listed configuration"
    );
}

async fn cold(rig: &mut Rig, original: api::HarnessCapabilities) -> (String, HarnessCapabilities) {
    rig.sample.calls().opened_capabilities = Some(original);
    let sid = rig.first().await;
    let caps = rig.caps(&sid);
    disconnect(rig, &sid, Disconnect::Unload, false).await;
    expect_state(rig, &sid, &caps, &Patch::default()).await;
    (sid, caps)
}

async fn unload_again(rig: &mut Rig, sid: &str, caps: &HarnessCapabilities, pending: &Patch) {
    let saved = rig.host.app().session_hub().session_configs()[sid].clone();
    disconnect(rig, sid, Disconnect::Unload, false).await;
    assert!(
        rig.host.app().session_hub().session_configs()[sid] == saved,
        "reload drift"
    );
    expect_state(rig, sid, caps, pending).await;
}

fn with_effort(mut cmd: CommandPayload, value: &str) -> CommandPayload {
    match &mut cmd {
        CommandPayload::SessionPrompt(q) => q.effort = Some(value.into()),
        CommandPayload::ExternalSessionPrompt(q) => q.effort = Some(value.into()),
        _ => unreachable!(),
    }
    cmd
}

fn request(rig: &Rig, sid: &str, value: &str, blob: &str, external: bool) -> CommandPayload {
    if external {
        external_first(rig, TEXT, value, Some(blob.into()))
    } else {
        prompt(sid, TEXT, Some(value), Some(blob.into()))
    }
}

async fn unchanged_rejection(rig: &mut Rig, sid: &str, cmd: CommandPayload, blob: &str) {
    let before = attempts(rig);
    let history = rig.history(sid).await;
    let probes = rig.sample.calls().negotiations;
    let saved = rig.host.app().session_hub().session_configs()[sid].clone();
    rejected(&mut rig.client, cmd, INVALID).await;
    assert_eq!(attempts(rig), before);
    assert_eq!(rig.sample.calls().negotiations, probes);
    assert!(
        rig.history(sid).await == history,
        "rejected input reached history"
    );
    assert_eq!(rig.client.read_summary(sid).await.queued_inputs, 0);
    assert!(
        rig.host.app().session_hub().session_configs()[sid] == saved,
        "rejection changed state"
    );
    assert_eq!(rig.attachment_state(blob), (1, 0));
    rig.release_unclaimed(blob).await;
}

async fn delivered(
    rig: &mut Rig,
    sid: &str,
    cmd: CommandPayload,
    blob: String,
    options: api::TurnPromptOptions,
) {
    let mut history = rig.history(sid).await;
    let before = attempts(rig);
    let CommandResponse::SessionPrompt(response) = rig.client.send_command(cmd).await.unwrap()
    else {
        panic!("ordinary prompt")
    };
    assert_eq!(response.session_id, sid);
    wait_retry(rig, sid).await;
    history.push(TEXT.into());
    assert!(rig.history(sid).await == history, "accepted input history");
    assert_eq!(rig.attachment_state(&blob), (0, 1));
    let c = rig.sample.calls();
    assert_eq!(c.prompts.len(), before.3 + 1);
    assert!(c.prompts.last() == Some(&options), "turn options");
    assert!(
        c.binding.inputs.last() == Some(&(TEXT.into(), vec![blob])),
        "body and attachment"
    );
}

#[derive(Clone, Copy)]
enum Edit {
    None,
    Invalid,
    Mode,
    Option,
    Model,
}

async fn apply_edit(rig: &mut Rig, sid: &str, edit: Edit) -> Patch {
    let intended = match edit {
        Edit::None => return Patch::default(),
        Edit::Invalid => {
            let saved = rig.host.app().session_hub().session_configs()[sid].clone();
            assert_eq!(
                rig.update(sid, patch("", "not-listed", &[])).await,
                Err(INVALID)
            );
            assert!(
                rig.host.app().session_hub().session_configs()[sid] == saved,
                "invalid permission"
            );
            return Patch::default();
        }
        Edit::Mode => patch("", "plan", &[]),
        Edit::Option => patch("", "", &[("other", "second")]),
        Edit::Model => patch("custom", "", &[]),
    };
    rig.update(sid, intended.clone()).await.unwrap();
    intended
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scenario {
    Same,
    Reversed,
    Effort,
    Legal,
}

async fn after_edit(case: Scenario, edit: Edit, value: &str, external: bool, reload: bool) {
    let original_turn = case == Scenario::Legal;
    let scope = if original_turn {
        Scope::Session
    } else {
        Scope::Turn
    };
    let op = (case == Scenario::Effort).then_some(api::Capability::Effort);
    let mut rig = Rig::configured(true, false, Some(scope), op).await;
    let catalog = api::Driver::capabilities(&rig.sample);
    let mut original = catalog.clone();
    original.option_descriptors.reverse();
    let (sid, caps) = cold(&mut rig, original).await;
    let first = caps
        .option_descriptors
        .iter()
        .find(|d| d.key == SHARED)
        .unwrap();
    assert_eq!(first.scope == SessionOptionScopeWire::Turn, original_turn);
    let pending = apply_edit(&mut rig, &sid, edit).await;
    assert_eq!(attempts(&rig), (1, 0, 0, 0));
    expect_state(&mut rig, &sid, &caps, &pending).await;
    if reload {
        unload_again(&mut rig, &sid, &caps, &pending).await;
    }
    if case == Scenario::Reversed {
        rig.sample.calls().opened_capabilities = Some(catalog);
    }
    let blob = rig.stage("edit").await;
    let mut cmd = request(&rig, &sid, value, &blob, external);
    if case == Scenario::Effort {
        rig.sample.calls().binding.effort_answer = Some(Ok(Observation::Supported));
        cmd = with_effort(cmd, "high");
    }
    let expected = if original_turn && !external {
        let mut options = api::TurnPromptOptions::default();
        if value != "base" {
            options.turn_options.insert(SHARED.into(), value.into());
        }
        delivered(&mut rig, &sid, cmd, blob, options).await;
        let sent: Vec<_> = (!pending.is_empty())
            .then_some(pending)
            .into_iter()
            .collect();
        assert!(rig.sample.calls().sent == sent, "pending edit delivery");
        assert_eq!(attempts(&rig), (1, 1, sent.len(), 1));
        Patch::default()
    } else {
        unchanged_rejection(&mut rig, &sid, cmd, &blob).await;
        assert_eq!(attempts(&rig), (1, 0, 0, 0));
        pending
    };
    expect_state(&mut rig, &sid, &caps, &expected).await;
    unload_again(&mut rig, &sid, &caps, &expected).await;
    rig.finish().await;
}

#[tokio::test]
async fn dbnd_007_catalog_edits_do_not_replace_original_option_order() {
    for case in [
        Scenario::Same,
        Scenario::Reversed,
        Scenario::Effort,
        Scenario::Legal,
    ] {
        for edit in [
            Edit::None,
            Edit::Invalid,
            Edit::Mode,
            Edit::Option,
            Edit::Model,
        ] {
            for external in [false, true] {
                for value in VALUES {
                    // 反序的外部入口在登记前即被目录拒绝，不能据此证明目标校验。
                    after_edit(case, edit, value, external, false).await;
                }
            }
        }
    }
}

#[tokio::test]
async fn dbnd_007_catalog_can_unload_after_staging_or_rejecting() {
    for edit in [Edit::Invalid, Edit::Mode, Edit::Option] {
        for case in [Scenario::Reversed, Scenario::Legal] {
            after_edit(case, edit, "changed", false, true).await;
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Prior {
    None,
    Effort,
    Fork,
    Review,
}

async fn legacy_lookup(prior: Prior, reverse: bool, external: bool, value: &str) {
    let mut rig = Rig::configured(
        false,
        false,
        Some(Scope::Turn),
        Some(api::Capability::ForkLatest),
    )
    .await;
    let catalog = api::Driver::capabilities(&rig.sample);
    assert!(catalog.supports_effort && catalog.supports_fork && !catalog.supports_review);
    let mut original = catalog.clone();
    original.option_descriptors.reverse();
    original.supports_fork = false;
    original.supports_effort = false;
    original.supported_efforts.clear();
    let (sid, caps) = cold(&mut rig, original).await;
    let before = catalog_reads(&rig);
    match prior {
        Prior::None => {}
        Prior::Effort => {
            let cmd = with_effort(prompt(&sid, "first", None, None), "outside");
            rejected(&mut rig.client, cmd, INVALID).await;
        }
        Prior::Fork => rejected(&mut rig.client, fork_request(&sid), UNSUPPORTED).await,
        Prior::Review => {
            rig.sample.calls().binding.reject_resume = true;
            let cmd = CommandPayload::SessionReview(SessionReviewParams {
                session_id: sid.clone(),
                target: ReviewTargetWire::UncommittedChanges,
            });
            rejected(
                &mut rig.client,
                cmd,
                ContractErrorCategory::InternalUnavailable,
            )
            .await;
        }
    }
    assert_eq!(catalog_reads(&rig) > before, prior != Prior::None);
    assert_eq!(
        attempts(&rig),
        (1, usize::from(prior == Prior::Review), 0, 0)
    );
    assert_eq!(rig.sample.calls().binding.forks, 0);
    assert_eq!(rig.sample.calls().binding.reviews, 0);
    expect_state(&mut rig, &sid, &caps, &Patch::default()).await;
    if reverse {
        rig.sample.calls().opened_capabilities = Some(catalog);
    }
    let blob = rig.stage("legacy").await;
    let cmd = request(&rig, &sid, value, &blob, external);
    unchanged_rejection(&mut rig, &sid, cmd, &blob).await;
    expect_state(&mut rig, &sid, &caps, &Patch::default()).await;
    unload_again(&mut rig, &sid, &caps, &Patch::default()).await;
    rig.finish().await;
}

#[tokio::test]
async fn dbnd_007_catalog_legacy_lookups_only_affect_the_requested_operation() {
    for prior in [Prior::None, Prior::Effort, Prior::Fork, Prior::Review] {
        for reverse in [false, true] {
            for external in [false, true] {
                for value in VALUES {
                    legacy_lookup(prior, reverse, external, value).await;
                }
            }
        }
    }
}

async fn empty_lookup(declared: bool, prior: Option<&str>, publish: bool, effort: &str) {
    let mut rig = Rig::with_scope(declared, false, Some(Scope::Turn)).await;
    let mut original = api::Driver::capabilities(&rig.sample);
    original.option_descriptors.clear();
    original.supported_efforts = vec!["low".into()];
    original.models = vec!["custom".into()];
    original.default_model = Some("custom".into());
    original.supports_steer = false;
    let (sid, caps) = cold(&mut rig, original).await;
    assert!(caps.option_descriptors.is_empty());
    assert_eq!(caps.supported_efforts, ["low"]);
    let blob = rig.stage("empty").await;
    let count = catalog_reads(&rig);
    if let Some(value) = prior {
        let cmd = prompt(&sid, "check", Some(value), Some(blob.clone()));
        rejected(&mut rig.client, cmd, INVALID).await;
    }
    assert_eq!(
        catalog_reads(&rig) - count,
        usize::from(prior == Some("outside"))
    );
    expect_state(&mut rig, &sid, &caps, &Patch::default()).await;
    let edit = if publish { Edit::Model } else { Edit::None };
    let pending = apply_edit(&mut rig, &sid, edit).await;
    expect_state(&mut rig, &sid, &caps, &pending).await;
    assert_eq!(rig.attachment_state(&blob), (1, 0));
    assert!(rig.history(&sid).await.is_empty());
    assert_eq!(attempts(&rig), (1, 0, 0, 0));
    let cmd = with_effort(prompt(&sid, TEXT, None, Some(blob.clone())), effort);
    let accepted = effort == "low";
    if accepted {
        let options = api::TurnPromptOptions {
            effort: Some(effort.into()),
            ..Default::default()
        };
        delivered(&mut rig, &sid, cmd, blob, options).await;
    } else {
        rejected(&mut rig.client, cmd, INVALID).await;
        assert!(rig.history(&sid).await.is_empty());
        assert_eq!(rig.attachment_state(&blob), (1, 0));
        rig.release_unclaimed(&blob).await;
    }
    let resumed = declared || accepted;
    let sent = usize::from(resumed && publish);
    assert_eq!(
        attempts(&rig),
        (1, usize::from(resumed), sent, usize::from(accepted))
    );
    if sent == 1 {
        assert!(
            rig.sample.calls().sent == [pending.clone()],
            "only staged model"
        );
    }
    let remaining = if resumed { Patch::default() } else { pending };
    expect_state(&mut rig, &sid, &caps, &remaining).await;
    unload_again(&mut rig, &sid, &caps, &remaining).await;
    rig.finish().await;
}

#[tokio::test]
async fn dbnd_007_catalog_empty_option_lookup_preserves_unrelated_dimensions() {
    for declared in [false, true] {
        for prior in [None, Some(" "), Some("outside")] {
            for publish in [false, true] {
                for effort in ["low", "high"] {
                    empty_lookup(declared, prior, publish, effort).await;
                }
            }
        }
    }
}

#[tokio::test]
async fn dbnd_007_catalog_empty_descriptors_still_require_the_next_handshake() {
    for reverse in [false, true] {
        let mut rig = Rig::with_scope(true, false, Some(Scope::Turn)).await;
        let mut original = api::Driver::capabilities(&rig.sample);
        original.option_descriptors.clear();
        let (sid, _) = cold(&mut rig, original).await;
        next_handshake(
            &rig,
            if reverse {
                Handshake::Reverse
            } else {
                Handshake::Same
            },
        );
        let blob = rig.stage("empty-positive").await;
        let cmd = request(&rig, &sid, "base", &blob, false);
        if reverse {
            rejected(&mut rig.client, cmd, INVALID).await;
            rig.release_unclaimed(&blob).await;
            assert!(rig.history(&sid).await.is_empty());
        } else {
            delivered(&mut rig, &sid, cmd, blob, api::TurnPromptOptions::default()).await;
        }
        assert_eq!(attempts(&rig), (1, 1, 0, usize::from(!reverse)));
        rig.finish().await;
    }
}

async fn check_session_values(
    rig: &mut Rig,
    sid: &str,
    caps: &HarnessCapabilities,
    staged: Option<&str>,
    applied: Option<&str>,
) {
    let update =
        |value: Option<&str>| value.map_or_else(Patch::default, |v| patch("", "", &[(SHARED, v)]));
    expect_state(rig, sid, caps, &update(staged)).await;
    let mut expected = patch("", "", &[(KEY, "observed")]).session_options;
    expected.extend(update(applied).session_options);
    let saved = rig.host.app().session_hub().session_configs()[sid].clone();
    assert!(
        saved.observed_session_options == expected,
        "observed session options"
    );
    expected.extend(update(staged).session_options);
    assert!(
        rig.listed(sid).await.session_options == expected,
        "listed session options"
    );
    assert!(
        saved.display_session_options() == expected,
        "display session options"
    );
}

async fn session_values(
    rig: &mut Rig,
    sid: &str,
    caps: &HarnessCapabilities,
    staged: Option<&str>,
    applied: Option<&str>,
) {
    check_session_values(rig, sid, caps, staged, applied).await;
    let update =
        |value: Option<&str>| value.map_or_else(Patch::default, |v| patch("", "", &[(SHARED, v)]));
    let sent: Vec<_> = applied.map(|v| update(Some(v))).into_iter().collect();
    assert!(
        rig.sample.calls().sent == sent,
        "single explicit session change"
    );
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Direct {
    Control,
    Wrong,
    Changed,
    BothTurn,
    BothSession,
}

async fn session_key(case: Direct, value: &str) {
    let scope = if case == Direct::BothTurn {
        Scope::Turn
    } else {
        Scope::Session
    };
    let mut rig = Rig::with_scope(true, false, Some(scope)).await;
    let catalog = api::Driver::capabilities(&rig.sample);
    let mut old = catalog.clone();
    if !matches!(case, Direct::BothTurn | Direct::BothSession) {
        old.option_descriptors.reverse();
    }
    let (sid, original) = cold(&mut rig, old).await;
    session_values(&mut rig, &sid, &original, None, None).await;
    let valid = case == Direct::BothSession;
    if case != Direct::Control {
        let edit = rig.update(&sid, patch("", "", &[(SHARED, value)])).await;
        assert_eq!(edit, if valid { Ok(()) } else { Err(INVALID) });
    }
    assert_eq!(attempts(&rig), (1, 0, 0, 0));
    session_values(&mut rig, &sid, &original, valid.then_some(value), None).await;
    if case == Direct::Changed {
        rig.sample.calls().opened_capabilities = Some(catalog);
    }
    let mut current = original.clone();
    if case == Direct::Changed {
        current.option_descriptors.reverse();
    }
    for n in 1..=2 {
        let cmd = prompt(&sid, TEXT, None, None);
        rig.client.send_command(cmd).await.unwrap();
        wait_retry(&mut rig, &sid).await;
        assert_eq!(attempts(&rig), (1, 1, usize::from(valid), n));
        assert!(
            rig.history(&sid).await == vec![TEXT; n],
            "ordinary prompt history"
        );
        session_values(&mut rig, &sid, &current, None, valid.then_some(value)).await;
        let c = rig.sample.calls();
        assert!(
            c.binding.inputs == vec![(TEXT.to_owned(), vec![]); n],
            "ordinary prompt input"
        );
        assert!(
            c.prompts == vec![api::TurnPromptOptions::default(); n],
            "no turn overrides"
        );
    }
    unload_again(&mut rig, &sid, &current, &Patch::default()).await;
    session_values(&mut rig, &sid, &current, None, valid.then_some(value)).await;
    rig.finish().await;
}

#[tokio::test]
async fn dbnd_008_catalog_wrong_session_key_cannot_block_two_plain_prompts() {
    for case in [
        Direct::Control,
        Direct::Wrong,
        Direct::Changed,
        Direct::BothTurn,
        Direct::BothSession,
    ] {
        for value in VALUES {
            session_key(case, value).await;
        }
    }
}

#[tokio::test]
async fn dbnd_008_catalog_distinguishes_hidden_and_missing_session_descriptors() {
    for value in VALUES {
        for hidden in [true, false] {
            let mut rig = Rig::with_scope(true, false, Some(Scope::Session)).await;
            let catalog = api::Driver::capabilities(&rig.sample);
            let mut old = catalog.clone();
            if hidden {
                old.option_descriptors.reverse();
            } else {
                old.option_descriptors.clear();
            }
            rig.sample.calls().opened_capabilities = Some(old);
            let sid = rig.first().await;
            if hidden {
                first_rejection(&mut rig, &sid, Scope::Turn).await;
            }
            disconnect(&mut rig, &sid, Disconnect::Unload, false).await;
            let original = rig.caps(&sid);
            let reads = catalog_reads(&rig);
            let before = attempts(&rig);
            let change = patch("", "", &[(SHARED, value)]);
            let result = rig.update(&sid, change).await;
            assert_eq!(result, if hidden { Err(INVALID) } else { Ok(()) });
            assert_eq!(catalog_reads(&rig) - reads, usize::from(!hidden));
            assert_eq!(attempts(&rig), before);
            let accepted = (!hidden).then_some(value);
            session_values(&mut rig, &sid, &original, accepted, None).await;
            rig.sample.calls().opened_capabilities = Some(catalog);
            rig.client
                .send_command(prompt(&sid, TEXT, None, None))
                .await
                .unwrap();
            wait_retry(&mut rig, &sid).await;
            assert_eq!(attempts(&rig), (1, 1, usize::from(!hidden), before.3 + 1));
            let current = rig.caps(&sid);
            let first = current.option_descriptors.iter().find(|d| d.key == SHARED);
            assert_eq!(first.unwrap().scope, SessionOptionScopeWire::Session);
            session_values(&mut rig, &sid, &current, None, accepted).await;
            rig.finish().await;
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Permission {
    WrongScope,
    WrongValue,
    NotListed,
    Supported,
}

#[tokio::test]
async fn dbnd_008_catalog_prechecks_the_session_key_before_pending_permission() {
    for case in [
        Permission::WrongScope,
        Permission::WrongValue,
        Permission::NotListed,
        Permission::Supported,
    ] {
        let mut rig = Rig::with_scope(true, true, Some(Scope::Session)).await;
        let mut original = api::Driver::capabilities(&rig.sample);
        if case == Permission::WrongScope {
            original.option_descriptors.reverse();
        }
        if case == Permission::WrongValue {
            original
                .option_descriptors
                .iter_mut()
                .find(|d| d.key == SHARED)
                .unwrap()
                .choices
                .retain(|c| c.value != "changed");
        }
        let (sid, caps) = cold(&mut rig, original).await;
        let mut next = api::Driver::capabilities(&rig.sample);
        if case == Permission::NotListed {
            next.permission_modes.retain(|m| m.id != "plan");
        }
        rig.sample.calls().opened_capabilities = Some(next);
        let saved = rig.host.app().session_hub().session_configs()[&sid].clone();
        let change = patch("", "plan", &[(SHARED, "changed")]);
        let result = rig.update(&sid, change.clone()).await;
        if case == Permission::Supported {
            result.unwrap();
            assert_eq!(attempts(&rig), (1, 1, 1, 0));
            assert!(
                rig.sample.calls().sent == [change],
                "confirmed permission and option"
            );
            let listed = rig.listed(&sid).await;
            assert_eq!(listed.permission_mode.as_deref(), Some("plan"));
            assert_eq!(listed.session_options[SHARED], "changed");
        } else {
            assert_eq!(result, Err(INVALID));
            let resumed = usize::from(case == Permission::NotListed);
            assert_eq!(attempts(&rig), (1, resumed, 0, 0));
            assert_eq!(rig.sample.calls().closed, 1 + resumed);
            assert!(
                rig.host.app().session_hub().session_configs()[&sid] == saved,
                "failed permission update"
            );
            expect_state(&mut rig, &sid, &caps, &Patch::default()).await;
        }
        rig.finish().await;
    }
}

#[tokio::test]
async fn dbnd_007_catalog_preserves_rejected_renewed_and_restricted_options() {
    for previous in [Previous::Healthy, Previous::Refused, Previous::Renewed] {
        let mut rig = Rig::with_scope(true, false, Some(Scope::Turn)).await;
        let mut original = api::Driver::capabilities(&rig.sample);
        let restricted = previous == Previous::Healthy;
        if restricted {
            original
                .option_descriptors
                .iter_mut()
                .find(|d| d.key == SHARED)
                .unwrap()
                .choices
                .retain(|c| c.value != "changed");
        } else {
            original.option_descriptors.reverse();
        }
        rig.sample.calls().opened_capabilities = Some(original);
        let sid = rig.first().await;
        if !restricted {
            first_rejection(&mut rig, &sid, Scope::Session).await;
            if previous == Previous::Renewed {
                rig.host.app().unload_session(&sid).await;
                rig.open(&sid).await.unwrap();
            }
        }
        disconnect(&mut rig, &sid, Disconnect::Unload, false).await;
        let caps = rig.caps(&sid);
        let pending = apply_edit(&mut rig, &sid, Edit::Mode).await;
        expect_state(&mut rig, &sid, &caps, &pending).await;
        for external in [false, true] {
            let blob = rig.stage("old").await;
            let cmd = request(&rig, &sid, "changed", &blob, external);
            unchanged_rejection(&mut rig, &sid, cmd, &blob).await;
        }
        unload_again(&mut rig, &sid, &caps, &pending).await;
        rig.finish().await;
    }
}

// 直接调用节点端口，分别确认普通打开、有配置打开及恢复都沿用原选路和登记。
#[tokio::test]
async fn dbnd_001_dispatch_three_bridge_paths_keep_the_identity_of_the_opened_handle() {
    for (declared, negotiated) in [
        (false, None),
        (true, None),
        (true, Some(api::Capability::Images)),
    ] {
        let rig = Rig::configured(declared, false, Some(Scope::Turn), negotiated).await;
        rig.sample.calls().binding.raw_projection = Some(api::HarnessCapabilities::default());
        let adapter = rig.host.harness_adapter();
        let spec = HarnessLaunchSpec {
            harness_id: ID.into(),
            workspace_path: rig.workspace.clone(),
            root_session_id: Some("bridge-case".into()),
        };
        for path in 0..3 {
            let opened = match path {
                0 => adapter.start_session(spec.clone()).await.unwrap(),
                1 => {
                    adapter
                        .start_session_with_config(
                            spec.clone(),
                            SessionOptionPatch {
                                session_options: [(KEY.into(), VALUE.into())].into(),
                                ..Default::default()
                            },
                        )
                        .await
                        .unwrap()
                        .session
                }
                _ => adapter
                    .resume_session(spec.clone(), "receipt:2".into())
                    .await
                    .unwrap(),
            };
            let native = opened.native_session_id.as_deref();
            let h = &opened.handle;
            assert!(
                opened
                    .session_capabilities
                    .as_ref()
                    .unwrap()
                    .supports_image_attachments
            );
            let expected = declared.then(|| opened.session_capabilities.clone().unwrap());
            let reads = catalog_reads(&rig);
            assert!(h.dispatch_capabilities() == expected, "receiver");
            assert!(
                h.current_binding_capabilities(spec.clone(), native) == expected,
                "publication"
            );
            assert_eq!(catalog_reads(&rig), reads);
            assert_eq!(rig.sample.calls().binding.projection_reads, 0);
            h.shutdown().await.unwrap();
        }
        {
            let calls = rig.sample.calls();
            assert_eq!(calls.declaration_reads, 1);
            assert_eq!(calls.starts.len(), 2);
            assert!(calls.starts[0] == Patch::default(), "ordinary start");
            assert!(
                calls.starts[1] == patch("", "", &[(KEY, VALUE)]),
                "initial settings"
            );
            assert_eq!(calls.resumes, ["receipt:2"]);
        }
        rig.finish().await;
    }
}
