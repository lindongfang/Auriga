//! DBND-008。会话创建、补交和主动重置独立检查，不以最终列表推断驱动实收。
use super::*;

#[derive(Clone, Copy)]
enum Duplicate {
    SameDefault,
    DifferentDefault,
    SameScope,
    NoDefault,
    WrongScope,
    Outside,
}

async fn setup(pending: bool, shape: Duplicate) -> Rig {
    let mut rig = Rig::with_scope(true, pending, Some(Scope::Session)).await;
    let mut catalog = api::Driver::capabilities(&rig.sample);
    let mut shared = catalog
        .option_descriptors
        .iter_mut()
        .filter(|d| d.key == SHARED);
    let first = shared.next().unwrap();
    let second = shared.next().unwrap();
    assert!(shared.next().is_none());
    if !matches!(shape, Duplicate::SameDefault) {
        second.default_value = Some("changed".into());
    }
    match shape {
        Duplicate::SameScope => second.scope = Scope::Session,
        Duplicate::NoDefault => first.default_value = None,
        Duplicate::WrongScope => {
            first.scope = Scope::Turn;
            second.scope = Scope::Session;
        }
        Duplicate::Outside => {
            first.choices.truncate(1);
            second.scope = Scope::Session;
        }
        Duplicate::SameDefault | Duplicate::DifferentDefault => {}
    }
    assert!(rig.sample.catalog.set(catalog).is_ok());
    rig.discover().await;
    rig
}

async fn verify_initial(
    mut rig: Rig,
    mode: &str,
    defer: bool,
    on_prompt: bool,
    value: &str,
    keep: bool,
) {
    rig.sample.calls().defer = defer;
    let supplied = patch("", mode, &[(SHARED, value)]);
    let sid = rig.create(supplied.clone()).await;
    let expected = if keep { supplied } else { patch("", mode, &[]) };
    let pending = rig.host.app().session_hub().session_configs();
    assert!(
        pending
            .get(&sid)
            .map(|s| &s.pending_override_session_options)
            .cloned()
            .unwrap_or_default()
            == expected.session_options,
        "pending options, pending mode={}, with mode={}, keep={keep}",
        rig.sample.pending_mode,
        !mode.is_empty()
    );
    assert!(
        rig.listed(&sid).await.session_options == expected.session_options,
        "initial list before opening"
    );
    let delayed = rig.sample.pending_mode && !mode.is_empty();
    let opening = if delayed {
        Patch::default()
    } else {
        expected.clone()
    };
    let update = ((delayed || defer) && !expected.is_empty()).then_some(expected);
    if !on_prompt {
        rig.open(&sid).await.unwrap();
        let caps = rig.caps(&sid);
        check_session_values(&mut rig, &sid, &caps, None, keep.then_some(value)).await;
    }
    rig.two_turns(&sid, false).await;
    {
        let calls = rig.sample.calls();
        assert!(
            calls.starts == [Patch::default(), opening],
            "actual creation options"
        );
        assert!(
            calls.sent == update.as_slice(),
            "actual post-open configuration"
        );
        assert!(calls.resumes.is_empty());
        assert_eq!(calls.prompts.len(), 2);
        assert!(
            calls
                .prompts
                .iter()
                .all(|p| *p == api::TurnPromptOptions::default())
        );
    }
    let caps = rig.caps(&sid);
    check_session_values(&mut rig, &sid, &caps, None, keep.then_some(value)).await;
    if keep && value != "base" {
        let reset = patch("", "", &[(SHARED, "base")]);
        rig.update(&sid, reset.clone()).await.unwrap();
        assert_eq!(rig.sample.calls().sent.len(), update.as_slice().len() + 1);
        assert!(
            rig.sample.calls().sent.last() == Some(&reset),
            "reset delivery"
        );
        check_session_values(&mut rig, &sid, &caps, None, Some("base")).await;
    }
    rig.finish().await;
}

#[tokio::test]
async fn dbnd_008_initial_same_key_defaults_preserve_delivery_and_reset() {
    for pending in [false, true] {
        for defer in [false, true] {
            for shape in [Duplicate::SameDefault, Duplicate::DifferentDefault] {
                for mode in ["", "plan"] {
                    for value in VALUES {
                        for on_prompt in [false, true] {
                            let rig = setup(pending, shape).await;
                            verify_initial(rig, mode, defer, on_prompt, value, value != "base")
                                .await;
                        }
                    }
                }
            }
        }
    }
}

#[tokio::test]
async fn dbnd_008_initial_first_descriptor_controls_default_and_validity() {
    for pending in [false, true] {
        for shape in [Duplicate::SameScope, Duplicate::NoDefault] {
            for value in VALUES {
                let rig = setup(pending, shape).await;
                let keep = value != "base" || matches!(shape, Duplicate::NoDefault);
                verify_initial(rig, "plan", false, false, value, keep).await;
            }
        }
        for shape in [Duplicate::WrongScope, Duplicate::Outside] {
            let mut rig = setup(pending, shape).await;
            let supplied = patch("", "plan", &[(SHARED, "changed")]);
            assert_eq!(rig.try_create(supplied).await.err(), Some(INVALID));
            assert_eq!(attempts(&rig), (1, 0, 0, 0));
            rig.finish().await;
        }
    }
}
