//! 先轮询每个确认到挂起点，保证等待者持有原来的协商槽。
use super::*;
use tokio::sync::oneshot;

type Confirmation<'a> = BoxFuture<'a, Result<Option<bool>, DriverError>>;
const LATER: DriverError = DriverError::InternalUnavailable;
const LIMIT: Duration = Duration::from_secs(5);

fn pause(f: &Fixture) -> oneshot::Sender<()> {
    let (tx, rx) = oneshot::channel();
    assert!(f.pending_probe.lock().unwrap().replace(rx).is_none());
    tx
}

fn waiting(mut request: Confirmation<'_>) -> Confirmation<'_> {
    assert!(request.as_mut().now_or_never().is_none());
    request
}

async fn reply(request: Confirmation<'_>) -> Result<Option<bool>, DriverError> {
    tokio::time::timeout(LIMIT, request).await.unwrap()
}

async fn deny(handle: &dyn HarnessSessionHandle, meter: &Meter) {
    meter.fail(NO);
    for level in ["low", "high"] {
        assert_eq!(
            handle.prompt_with_effort("t", &[], Some(level)).await,
            Err(NO)
        );
    }
    assert_eq!(handle.observed_capability(C::Effort), O::Unsupported);
    meter.expect_received(&[effort("t", &[], Some("low"))]);
    meter.expect(&["effort"]);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    Cancel,
    Fail,
    Positive,
}

async fn end_first(first: Confirmation<'_>, release: oneshot::Sender<()>, end: End) {
    if end == End::Cancel {
        drop(first);
        assert!(release.send(()).is_err());
    } else {
        release.send(()).unwrap();
        let expected = if end == End::Fail {
            Err(LATER)
        } else {
            Ok(Some(false))
        };
        assert_eq!(reply(first).await, expected);
    }
}

async fn check_waiters(
    resume: bool,
    denied: bool,
    end: End,
    answer: Result<O, DriverError>,
    multiple: bool,
) {
    let (registry, f, meter) = configurable_rig(sample(), D::Fixed, Some(C::Effort));
    let opened = open(&registry, &f, resume).await;
    let h = opened.handle;
    let b = registry.backend_for("fixture").unwrap();
    let target = spec();
    let confirm = || b.confirm_operation(&target, Some("yes"), C::Effort);
    let release = pause(&f);
    let first = waiting(confirm());
    let mut second = waiting(confirm());
    let mut third = multiple.then(|| waiting(confirm()));
    assert!(f.pending_probe.lock().unwrap().is_none());
    assert_eq!(f.probes.load(Ordering::Relaxed), 1);
    let mut expected = opened.session_capabilities.unwrap();
    if denied {
        deny(h.as_ref(), &meter).await;
        expected.supports_effort = false;
        expected.supported_efforts.clear();
    }
    let check = || {
        assert!(
            h.effective_capabilities().as_ref() == Some(&expected),
            "effective handle"
        );
        assert!(
            h.current_binding_capabilities(&target, Some("yes"))
                .as_ref()
                == Some(&expected),
            "active lease"
        );
        assert!(
            b.capabilities_for_binding(&target, Some("yes")).as_ref() == Some(&expected),
            "target"
        );
    };
    check();
    *f.negotiated.lock().unwrap() = Some(answer);
    end_first(first, release, end).await;
    if !denied && let Some(waiter) = &mut third {
        *f.negotiated.lock().unwrap() = Some(Ok(O::Supported));
        let allow = pause(&f);
        assert!(second.as_mut().now_or_never().is_none());
        assert!(waiter.as_mut().now_or_never().is_none());
        assert!(f.pending_probe.lock().unwrap().is_none());
        assert_eq!(f.probes.load(Ordering::Relaxed), 2);
        allow.send(()).unwrap();
    }
    let result = Ok(Some(!denied));
    assert_eq!(reply(second).await, result);
    if let Some(waiter) = third {
        assert_eq!(reply(waiter).await, result);
    }
    assert_eq!(reply(confirm()).await, result);
    assert_eq!(f.probes.load(Ordering::Relaxed), if denied { 1 } else { 2 });
    assert_eq!(f.created.load(Ordering::Relaxed), 1);
    assert_eq!(f.reports.lock().unwrap().len(), 1);
    assert_eq!(f.resumes.load(Ordering::Relaxed), usize::from(resume));
    check();
    meter.expect_received(&[]);
    meter.expect(&[]);
}

#[tokio::test]
async fn dbnd_001_handoff_rechecks_denial_after_cancellation_or_error() {
    for resume in [false, true] {
        for (denied, end, answer) in [
            (false, End::Cancel, Ok(O::Supported)),
            (true, End::Positive, Ok(O::Supported)),
            (true, End::Fail, Err(LATER)),
            (true, End::Cancel, Ok(O::Supported)),
            (true, End::Cancel, Err(LATER)),
        ] {
            check_waiters(resume, denied, end, answer, false).await;
        }
    }
}

#[tokio::test]
async fn dbnd_001_handoff_shares_one_retry_only_without_a_denial() {
    for resume in [false, true] {
        for end in [End::Cancel, End::Fail] {
            for denied in [false, true] {
                let answer = if end == End::Fail {
                    Err(LATER)
                } else {
                    Ok(O::Supported)
                };
                check_waiters(resume, denied, end, answer, true).await;
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Change {
    Deny,
    Replace,
    Invalidate,
    Renew,
    None,
}

fn change_binding(
    change: Change,
    backend: &dyn HarnessDriverBackend,
    fixture: &Arc<Fixture>,
    handle: &dyn HarnessSessionHandle,
    meter: &Meter,
) -> Option<Arc<dyn HarnessSessionHandle>> {
    if change == Change::Deny {
        deny(handle, meter).now_or_never().unwrap();
    }
    if matches!(change, Change::Invalidate | Change::Renew) {
        backend.bump_harness_generation("fixture");
    }
    matches!(change, Change::Replace | Change::Renew).then(|| {
        backend
            .resume_session(spec(), "yes".into(), runtime(fixture))
            .now_or_never()
            .unwrap()
            .unwrap()
            .handle
    })
}

async fn check_identity(change: Change, during_callback: bool, denied: bool, end: End) {
    let (registry, f, meter) = configurable_rig(sample(), D::Fixed, Some(C::Effort));
    let h = open(&registry, &f, false).await.handle;
    let b = registry.backend_for("fixture").unwrap();
    let sibling = registry
        .open(
            HarnessLaunchSpec {
                root_session_id: Some("sibling".into()),
                ..spec()
            },
            Patch::default(),
            None,
        )
        .await
        .unwrap()
        .handle;
    let unchanged = sibling.effective_capabilities();
    let target = spec();
    let confirm = || b.confirm_operation(&target, Some("yes"), C::Effort);
    let release = pause(&f);
    let first = waiting(confirm());
    let waiter = waiting(confirm());
    assert_eq!(f.probes.load(Ordering::Relaxed), 1);
    if denied {
        deny(h.as_ref(), &meter).await;
    }
    let (enter, entered) = std::sync::mpsc::channel();
    let (exit, changed) = std::sync::mpsc::channel();
    let worker = if during_callback {
        let (backend, fixture, handle, m) = (b.clone(), f.clone(), h.clone(), meter.clone());
        *f.effort_check.lock().unwrap() = Some(Box::new(move || {
            enter.send(()).unwrap();
            changed.recv_timeout(LIMIT).unwrap();
        }));
        Some(std::thread::spawn(move || {
            entered.recv_timeout(LIMIT).unwrap();
            let fresh = change_binding(change, backend.as_ref(), &fixture, handle.as_ref(), &m);
            exit.send(()).unwrap();
            fresh
        }))
    } else {
        None
    };
    let mut fresh = None;
    if !during_callback {
        fresh = change_binding(change, b.as_ref(), &f, h.as_ref(), &meter);
    }
    *f.negotiated.lock().unwrap() = Some(Err(LATER));
    end_first(first, release, end).await;
    *f.negotiated.lock().unwrap() = Some(Ok(O::Supported));
    let result = reply(waiter).await;
    if let Some(worker) = worker {
        fresh = worker.join().unwrap();
    }
    let expected = match change {
        Change::None => Ok(Some(true)),
        Change::Deny => Ok(Some(false)),
        _ => Err(LATER),
    };
    assert_eq!(result, expected);
    let count = 1 + usize::from(change == Change::None);
    assert_eq!(f.probes.load(Ordering::Relaxed), count);
    assert_eq!(
        f.resumes.load(Ordering::Relaxed),
        usize::from(fresh.is_some())
    );
    assert_eq!(
        f.reports.lock().unwrap().len(),
        2 + usize::from(fresh.is_some())
    );
    assert_eq!(f.created.load(Ordering::Relaxed), 1);
    assert_eq!(f.closes.load(Ordering::Relaxed), 0);
    drop(h);
    if change == Change::Invalidate {
        fresh = Some(open(&registry, &f, true).await.handle);
    }
    if let Some(new) = fresh {
        assert!(
            new.current_binding_capabilities(&target, Some("yes"))
                .unwrap()
                .supports_effort
        );
        assert_eq!(reply(confirm()).await, Ok(Some(true)));
        assert_eq!(f.probes.load(Ordering::Relaxed), count + 1);
        new.prompt_with_effort("new", &[], Some("high"))
            .await
            .unwrap();
        meter.expect_received(&[effort("new", &[], Some("high"))]);
        meter.expect(&["effort"]);
    }
    assert!(
        sibling.effective_capabilities() == unchanged,
        "sibling handle"
    );
    meter.expect_received(&[]);
    meter.expect(&[]);
}

#[tokio::test]
async fn dbnd_006_handoff_requires_the_original_record_even_after_a_denial() {
    for change in [Change::Replace, Change::Invalidate, Change::Renew] {
        for denied in [false, true] {
            for end in [End::Cancel, End::Fail] {
                check_identity(change, false, denied, end).await;
            }
        }
    }
}

#[tokio::test]
async fn dbnd_006_handoff_rechecks_after_the_entry_callback_before_negotiation() {
    for change in [
        Change::Deny,
        Change::Replace,
        Change::Invalidate,
        Change::None,
    ] {
        for end in [End::Cancel, End::Fail] {
            check_identity(change, true, false, end).await;
        }
    }
}
