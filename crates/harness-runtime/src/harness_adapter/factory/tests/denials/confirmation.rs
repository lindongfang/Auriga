//! 协商应等发起记录、反证及入口核实后才向同步读者发布结果。
use super::*;
use futures_util::FutureExt;
use std::time::Duration;

mod handoff;

async fn confirm_while_reading(
    fixture: &Fixture,
    meter: &Arc<Meter>,
    handle: &Arc<dyn HarnessSessionHandle>,
    b: &dyn HarnessDriverBackend,
    op: C,
    contradicts: bool,
    remove: bool,
) {
    let supported = !contradicts && !remove;
    let (begin, started) = std::sync::mpsc::channel();
    let (finish, done) = std::sync::mpsc::channel();
    let (callback, immediate) = std::sync::mpsc::channel();
    let direct = handle.clone();
    let observer = handle.clone();
    let limit = Duration::from_secs(5);
    let writer = std::thread::spawn(move || {
        started.recv_timeout(limit).unwrap();
        let state = observer.observed_capability(op);
        let retained = observer.accepts_retained_model();
        let exposed = observer.structured().is_some();
        let patch = config("custom", "", &[]);
        let result = if op == C::Models {
            observer.set_session_config(&patch).now_or_never()
        } else {
            None
        };
        finish.send(()).unwrap();
        (state, retained, exposed, result)
    });
    let entry = meter.clone();
    *fixture.after_negotiation.lock().unwrap() = Some(Box::new(move || {
        callback
            .send((
                direct.observed_capability(op),
                direct.accepts_retained_model(),
                direct.structured().is_some(),
            ))
            .unwrap();
        begin.send(()).unwrap();
        done.recv_timeout(limit).unwrap();
        entry.no_content.store(remove, Ordering::Relaxed);
        contradicts
    }));
    let target = spec();
    let (first, second) = tokio::join!(
        b.confirm_operation(&target, Some("yes"), op),
        b.confirm_operation(&target, Some("yes"), op)
    );
    assert_eq!(first, Ok(Some(supported)));
    assert_eq!(second, first);
    let (state, retained, exposed, result) = writer.join().unwrap();
    let (during, retained_in_callback, view) = immediate.recv_timeout(limit).unwrap();
    assert_eq!(during, O::Unknown);
    assert_eq!(
        state,
        O::Unknown,
        "before final check: retained={retained:?}, exposed={exposed}, model_result={result:?}"
    );
    if op == C::Models {
        assert_eq!(retained_in_callback, None);
        assert_eq!(retained, None);
        assert_eq!(result, Some(Err(Failure::new(NO))));
    } else {
        assert!(!view);
        assert!(!exposed);
    }
}

#[tokio::test]
async fn dbnd_r1_pending_confirmation_does_not_publish_the_drivers_unchecked_answer() {
    for op in [C::Models, C::StructuredContent] {
        for resume in [false, true] {
            for (contradicts, remove) in [(true, false), (false, false), (false, true)] {
                if remove && op != C::StructuredContent {
                    continue;
                }
                let supported = !contradicts && !remove;
                let (registry, fixture, meter) = configurable_rig(sample(), D::Fixed, Some(op));
                *meter.structured_state.lock().unwrap() = Some(O::Unknown);
                let opened = open(&registry, &fixture, resume).await;
                let initial = opened.session_capabilities.clone();
                let handle = opened.handle;
                let b = registry.backend_for("fixture").unwrap();
                let sibling = HarnessLaunchSpec {
                    root_session_id: Some("sibling".into()),
                    ..spec()
                };
                let other = registry
                    .open(sibling.clone(), Patch::default(), None)
                    .await
                    .unwrap();
                let unchanged = other.handle.effective_capabilities();
                let catalog = b.capabilities();
                let target = spec();
                confirm_while_reading(
                    &fixture,
                    &meter,
                    &handle,
                    b.as_ref(),
                    op,
                    contradicts,
                    remove,
                )
                .await;
                assert_eq!(opened.session_capabilities, initial);
                assert_eq!(opened.initial_model.as_deref(), Some("observed"));
                assert_eq!(b.capabilities(), catalog);
                assert_eq!(other.handle.effective_capabilities(), unchanged);
                assert_eq!(b.capabilities_for_binding(&sibling, Some("yes")), unchanged);
                assert_eq!(
                    handle.observed_capability(op),
                    if supported {
                        O::Supported
                    } else {
                        O::Unsupported
                    }
                );
                assert_eq!(fixture.probes.load(Ordering::Relaxed), 1);
                meter.expect(&[]);
                if op == C::Models {
                    let patch = config("custom", "", &[]);
                    let retry = handle.set_session_config(&patch).await;
                    if contradicts {
                        assert_eq!(retry, Err(Failure::new(NO)));
                        for caps in [
                            handle.effective_capabilities().unwrap(),
                            b.capabilities_for_binding(&target, Some("yes")).unwrap(),
                            handle
                                .current_binding_capabilities(&target, Some("yes"))
                                .unwrap(),
                        ] {
                            assert!(caps.models.is_empty() && caps.default_model.is_none());
                        }
                        meter.expect_received(&[]);
                    } else {
                        retry.unwrap();
                        meter.expect_received(&[Received::Config(patch)]);
                    }
                } else {
                    assert_eq!(handle.structured().is_some(), supported);
                    if supported {
                        let blocks = vec![
                            ContentBlock::Text("  first\n".into()),
                            ContentBlock::Text("second".into()),
                        ];
                        let (tx, mut rx) = mpsc::channel(1);
                        let options = TurnPromptOptions::default();
                        handle
                            .structured()
                            .unwrap()
                            .prompt_content(&blocks, &options, tx)
                            .await
                            .unwrap();
                        assert!(rx.recv().await.unwrap().blocks == blocks, "changed content");
                        meter.expect_received(&[Received::Content(blocks, options)]);
                        meter.no_content.store(true, Ordering::Relaxed);
                        assert_eq!(
                            b.confirm_operation(&target, Some("yes"), op).await,
                            Ok(Some(false))
                        );
                        meter.no_content.store(false, Ordering::Relaxed);
                        assert!(handle.structured().is_none());
                        assert_eq!(fixture.probes.load(Ordering::Relaxed), 1);
                    } else {
                        meter.expect_received(&[]);
                    }
                }
            }
        }
    }
}

#[tokio::test]
async fn dbnd_001_dropping_the_only_waiter_leaves_confirmation_retryable() {
    let (registry, f, meter) = rig(sample(), D::Negotiated);
    let opened = open(&registry, &f, false).await;
    let b = registry.backend_for("fixture").unwrap();
    let target = spec();
    let confirm = || b.confirm_operation(&target, Some("yes"), C::Models);
    let (release, pending) = tokio::sync::oneshot::channel();
    *f.pending_probe.lock().unwrap() = Some(pending);
    assert!(confirm().now_or_never().is_none());
    assert_eq!(f.probes.load(Ordering::Relaxed), 1);
    assert!(release.send(()).is_err());
    assert_eq!(opened.handle.accepts_retained_model(), None);
    assert_eq!(confirm().await, Ok(Some(true)));
    assert_eq!(opened.handle.accepts_retained_model(), Some(true));
    assert_eq!(f.probes.load(Ordering::Relaxed), 2);
    meter.expect_received(&[]);
}

#[tokio::test]
async fn dbnd_006_replacing_the_record_while_checking_a_positive_answer_invalidates_it() {
    for op in [C::Models, C::StructuredContent] {
        for bump in [false, true] {
            let (registry, f, meter) = configurable_rig(sample(), D::Fixed, Some(op));
            *meter.structured_state.lock().unwrap() = Some(O::Unknown);
            let old = open(&registry, &f, false).await;
            let b = registry.backend_for("fixture").unwrap();
            let other = b.clone();
            let fixture = f.clone();
            let (sent, fresh) = std::sync::mpsc::channel();
            *f.after_negotiation.lock().unwrap() = Some(Box::new(move || {
                if bump {
                    other.bump_harness_generation("fixture");
                }
                let new = other
                    .resume_session(spec(), "yes".into(), runtime(&fixture))
                    .now_or_never()
                    .expect("synchronous fixture")
                    .unwrap();
                sent.send(new.handle).unwrap();
                false
            }));
            let result = b.confirm_operation(&spec(), Some("yes"), op).await;
            assert_eq!(result, Err(DriverError::InternalUnavailable));
            let current = fresh.recv_timeout(Duration::from_secs(5)).unwrap();
            assert_eq!(current.observed_capability(op), O::Unknown);
            assert_eq!(old.handle.observed_capability(op), O::Unknown);
            assert!(
                old.handle
                    .current_binding_capabilities(&spec(), Some("yes"))
                    .is_none()
            );
            assert_eq!(
                b.confirm_operation(&spec(), Some("yes"), op).await,
                Ok(Some(true))
            );
            assert_eq!(current.observed_capability(op), O::Supported);
            assert_eq!(f.probes.load(Ordering::Relaxed), 2);
        }
    }
}
