use super::*;
use auriga_harness_api::{Capability as C, ReviewTarget};

#[tokio::test]
async fn cold_resume_checks_constructed_driver_but_unknown_can_try() {
    for (declaration, denied) in [(D::Fixed, true), (D::Negotiated, false)] {
        let (registry, f) = setup(Some(Declarations::default().with(C::Resume, declaration)));
        f.contradiction.store(denied, Ordering::Relaxed);
        let backend = registry.backend_for("fixture").unwrap();
        for _ in 0..if denied { 2 } else { 1 } {
            if !denied {
                assert!(!backend.capabilities().supports_native_resume);
            }
            let result = backend
                .resume_session(spec(), "unknown".into(), runtime(&f))
                .await;
            assert_eq!(
                result.err(),
                denied.then_some(DriverError::CapabilityUnsupported)
            );
        }
        assert_eq!(f.created.load(Ordering::Relaxed), 1);
        assert_eq!(f.probes.load(Ordering::Relaxed), usize::from(!denied));
        assert_eq!(f.reports.lock().unwrap().len(), usize::from(!denied));
        assert!(!backend.capabilities().supports_native_resume);
        assert_eq!(f.resumes.load(Ordering::Relaxed), usize::from(!denied));
    }
}

#[tokio::test]
async fn old_fork_denial_cannot_cross_rebind() {
    for change_generation in [false, true] {
        let (registry, f) = setup(Some(
            Declarations::default()
                .with(C::Resume, D::Fixed)
                .with(C::ForkLatest, D::Fixed),
        ));
        let b = registry.backend_for("fixture").unwrap();
        let open = || b.resume_session(spec(), "yes".into(), runtime(&f));
        let a = open().await.unwrap();
        f.reject_fork.store(true, Ordering::Relaxed);
        let fork = || b.fork_thread(spec(), "yes".into(), runtime(&f));
        let (old, new) = tokio::join!(biased;fork(),async{
            assert_eq!(f.calls.load(Ordering::Relaxed),1);
            a.handle.shutdown().await.unwrap();
            if change_generation{b.bump_harness_generation("fixture");}
            open().await.unwrap()
        });
        assert_eq!(old, Err(DriverError::CapabilityUnsupported));
        assert!(new.handle.effective_capabilities().unwrap().supports_fork);
        assert!(b.capabilities().supports_fork);
        assert!(!a.handle.effective_capabilities().unwrap().supports_fork);
        f.reject_fork.store(false, Ordering::Relaxed);
        assert_eq!(fork().await.unwrap(), "forked");
        assert_eq!(f.calls.load(Ordering::Relaxed), 2);
    }
}

#[tokio::test]
async fn dbnd_r1_fork_denial_evidence_expires_with_the_dispatched_record() {
    for (invalidate, replace, temporary) in [
        (false, false, false),
        (false, true, false),
        (true, false, false),
        (true, true, false),
        (false, false, true),
    ] {
        let (registry, f) = setup(Some(
            Declarations::default()
                .with(C::Resume, D::Fixed)
                .with(C::ForkLatest, D::Negotiated),
        ));
        let b = registry.backend_for("fixture").unwrap();
        let source = spec();
        let target = HarnessLaunchSpec {
            workspace_path: "other".into(),
            ..spec()
        };
        let supported = || {
            b.capabilities_for_binding(&source, Some("yes"))
                .unwrap()
                .supports_fork
        };
        assert!(!b.capabilities().supports_fork);
        assert_eq!(
            b.confirm_operation(&source, Some("yes"), C::ForkLatest)
                .await,
            Ok(Some(true))
        );
        assert!(supported());
        f.reject_fork.store(true, Ordering::Relaxed);
        f.temporary_fork.store(temporary, Ordering::Relaxed);
        let mut check = None;
        let (result, replacement) = tokio::join!(biased;
        b.fork_with_denial_check(source.workspace_path.clone(),target.clone(),"yes".into(),runtime(&f),&mut check),
        async {
            assert_eq!(f.calls.load(Ordering::Relaxed),1);
            if invalidate {
                b.bump_harness_generation("fixture");
            }
            let opened=if replace {
                Some(b.resume_session(source.clone(),"yes".into(),runtime(&f)).await.unwrap())
            } else {None};
            assert_eq!(supported(),!invalidate || replace);
            opened
        });
        let current = !invalidate && !replace && !temporary;
        if temporary {
            assert_eq!(result, Err(DriverError::InternalUnavailable));
            assert!(check.is_none());
        } else {
            assert_eq!(result, Err(DriverError::CapabilityUnsupported));
            assert_eq!(check.unwrap()(&source, Some("yes")), current);
        }
        assert_eq!(supported(), replace || temporary);
        drop(replacement);
        assert_eq!(supported(), replace || temporary);
        assert_eq!(f.probes.load(Ordering::Relaxed), 1);
        assert_eq!(f.resumes.load(Ordering::Relaxed), usize::from(replace));
        f.reject_fork.store(false, Ordering::Relaxed);
        f.temporary_fork.store(false, Ordering::Relaxed);
        let retry = b
            .fork_from_workspace(source.workspace_path, target, "yes".into(), runtime(&f))
            .await;
        if current {
            assert_eq!(retry, Err(DriverError::CapabilityUnsupported));
        } else {
            assert_eq!(retry, Ok("forked".into()));
        }
        let calls = 1 + usize::from(!current);
        assert_eq!(f.calls.load(Ordering::Relaxed), calls);
        assert_eq!(
            f.probes.load(Ordering::Relaxed),
            1 + usize::from(replace || invalidate)
        );
        assert_eq!(*f.fork_targets.lock().unwrap(), vec!["other"; calls]);
    }
}

async fn reject_mismatched_checks(
    b: &dyn HarnessDriverBackend,
    f: &Arc<Fixture>,
    target: &HarnessLaunchSpec,
) {
    let source = spec();
    for (candidate, native, replace) in [
        (target.clone(), Some("yes"), false),
        (
            HarnessLaunchSpec {
                harness_id: "different".into(),
                ..spec()
            },
            Some("yes"),
            false,
        ),
        (
            HarnessLaunchSpec {
                root_session_id: None,
                ..spec()
            },
            Some("yes"),
            false,
        ),
        (spec(), Some("different"), false),
        (spec(), None, false),
        (spec(), Some("yes"), true),
    ] {
        let mut check = None;
        let retry = b
            .fork_with_denial_check(
                source.workspace_path.clone(),
                target.clone(),
                "yes".into(),
                runtime(f),
                &mut check,
            )
            .await;
        assert_eq!(retry, Err(DriverError::CapabilityUnsupported));
        // 最后一组保留相同的四个标识，但在执行核验前换成同号新记录。
        let rebound = if replace {
            Some(
                b.resume_session(spec(), "yes".into(), runtime(f))
                    .await
                    .unwrap(),
            )
        } else {
            None
        };
        assert!(!check.unwrap()(&candidate, native));
        if let Some(new) = rebound {
            assert!(new.handle.effective_capabilities().unwrap().supports_fork);
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum ForkRefusal {
    Negotiation,
    LostEntry,
    Dispatched,
}

#[tokio::test]
async fn dbnd_006_active_fork_checks_the_original_source_at_each_refusal_point() {
    for phase in [
        ForkRefusal::Negotiation,
        ForkRefusal::LostEntry,
        ForkRefusal::Dispatched,
    ] {
        let (registry, f) = setup(Some(
            Declarations::default()
                .with(C::Resume, D::Fixed)
                .with(C::ForkLatest, D::Negotiated),
        ));
        let b = registry.backend_for("fixture").unwrap();
        let source = spec();
        let target = HarnessLaunchSpec {
            workspace_path: "other".into(),
            ..spec()
        };
        let opened = registry
            .open(spec(), HarnessInitialSessionConfig::default(), None)
            .await
            .unwrap();
        assert!(
            opened
                .handle
                .effective_capabilities()
                .unwrap()
                .supports_fork
        );
        if phase == ForkRefusal::Negotiation {
            *f.negotiated.lock().unwrap() = Some(Ok(O::Unsupported));
        }
        f.reject_fork.store(true, Ordering::Relaxed);
        let mut check = None;
        let (result, ()) = tokio::join!(biased;
            b.fork_with_denial_check(source.workspace_path.clone(), target.clone(), "yes".into(), runtime(&f), &mut check),
            async {
                assert_eq!(f.probes.load(Ordering::Relaxed), 1);
                assert_eq!(f.calls.load(Ordering::Relaxed), 0);
                f.hide_fork.store(phase == ForkRefusal::LostEntry, Ordering::Relaxed);
            }
        );
        assert_eq!(result, Err(DriverError::CapabilityUnsupported));
        f.hide_fork.store(false, Ordering::Relaxed);
        assert!(check.unwrap()(&source, Some("yes")));
        assert!(
            !opened
                .handle
                .effective_capabilities()
                .unwrap()
                .supports_fork
        );
        reject_mismatched_checks(b.as_ref(), &f, &target).await;
        assert_eq!(
            f.calls.load(Ordering::Relaxed),
            usize::from(phase == ForkRefusal::Dispatched)
        );
        assert_eq!(f.probes.load(Ordering::Relaxed), 1);
    }
}

#[tokio::test]
async fn dbnd_006_invalid_cancelled_or_timed_out_fork_cannot_supply_a_denial() {
    let (registry, f) = setup(Some(
        Declarations::default().with(C::ForkLatest, D::Negotiated),
    ));
    let b = registry.backend_for("fixture").unwrap();
    let opened = registry
        .open(spec(), HarnessInitialSessionConfig::default(), None)
        .await
        .unwrap();
    for (id, cancel) in [(" ", false), ("yes", true), ("yes", false)] {
        let mut rt = runtime(&f);
        let mut check = None;
        let (release, pending) = tokio::sync::oneshot::channel();
        *f.pending_probe.lock().unwrap() = Some(pending);
        if cancel {
            rt.shutdown_token.cancel();
        } else {
            rt.request_timeout = std::time::Duration::from_millis(40);
        }
        let result = b
            .fork_with_denial_check("work".into(), spec(), id.into(), rt, &mut check)
            .await;
        if id.trim().is_empty() {
            assert_eq!(result, Err(DriverError::InvalidRequest));
        } else {
            assert_eq!(result, Err(DriverError::InternalUnavailable));
        }
        assert_eq!(release.send(()).is_err(), !cancel && id == "yes");
        assert!(check.is_none());
        assert!(
            opened
                .handle
                .effective_capabilities()
                .unwrap()
                .supports_fork
        );
        assert_eq!(f.calls.load(Ordering::Relaxed), 0);
    }
    assert_eq!(f.probes.load(Ordering::Relaxed), 1);
    assert_eq!(
        b.fork_thread(spec(), "yes".into(), runtime(&f)).await,
        Ok("forked".into())
    );
    assert_eq!(f.calls.load(Ordering::Relaxed), 1);
    assert_eq!(f.probes.load(Ordering::Relaxed), 2);
}

struct Reject(AtomicUsize);
impl HarnessSessionHandle for Reject {
    fn prompt(&self, _: &str, _: &[String]) -> BoxFuture<'_, Result<(), DriverError>> {
        unreachable!()
    }
    fn cancel(&self) -> BoxFuture<'_, Result<(), DriverError>> {
        unreachable!()
    }
    fn shutdown(&self) -> BoxFuture<'_, Result<(), DriverError>> {
        unreachable!()
    }
    fn steer<'a>(
        &'a self,
        _: &'a str,
        _: &'a [String],
        _: &'a str,
    ) -> BoxFuture<'a, Result<String, DriverError>> {
        self.0.fetch_add(1, Ordering::Relaxed);
        Box::pin(async { Err(DriverError::CapabilityUnsupported) })
    }
    fn revert_thread<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<(), DriverError>> {
        self.0.fetch_add(1, Ordering::Relaxed);
        Box::pin(async { Err(DriverError::CapabilityUnsupported) })
    }
    fn start_review(&self, _: ReviewTarget) -> BoxFuture<'_, Result<String, DriverError>> {
        self.0.fetch_add(1, Ordering::Relaxed);
        Box::pin(async { Err(DriverError::CapabilityUnsupported) })
    }
}
#[tokio::test]
async fn session_denials_are_visible_and_not_reissued() {
    let inner = Arc::new(Reject(AtomicUsize::new(0)));
    let handle = super::super::session::BoundSession::bind(
        inner.clone(),
        &mut HarnessCapabilities {
            supports_review: true,
            supports_revert: true,
            supports_steer: true,
            ..Default::default()
        },
        &Declarations::default()
            .with(C::Review, D::Fixed)
            .with(C::Steer, D::Fixed)
            .with(C::Revert, D::Fixed),
        None,
        |_| true,
        |_| Some(Lease::default()),
    )
    .unwrap();
    for _ in 0..2 {
        assert_eq!(
            handle.start_review(ReviewTarget::UncommittedChanges).await,
            Err(DriverError::CapabilityUnsupported)
        );
        assert_eq!(
            handle.steer("text", &[], "turn").await,
            Err(DriverError::CapabilityUnsupported)
        );
        assert_eq!(
            handle.revert_thread("turn").await,
            Err(DriverError::CapabilityUnsupported)
        );
        let c = handle.effective_capabilities().unwrap();
        assert!(!c.supports_review && !c.supports_steer && !c.supports_revert);
        for op in [C::Review, C::Steer, C::Revert] {
            assert_eq!(handle.observed_capability(op), O::Unsupported);
        }
    }
    assert_eq!(inner.0.load(Ordering::Relaxed), 3);
}

#[tokio::test]
async fn denial_narrows_only_the_source_and_rebind_restores_it() {
    let (registry, f) = setup(Some(Declarations::default().with(C::ForkLatest, D::Fixed)));
    let b = registry.backend_for("fixture").unwrap();
    let session = registry
        .open(spec(), HarnessInitialSessionConfig::default(), None)
        .await
        .unwrap();
    let fork = |s| b.fork_thread(s, "yes".into(), runtime(&f));
    let supports = |s: &HarnessLaunchSpec| {
        b.capabilities_for_binding(s, Some("yes"))
            .unwrap()
            .supports_fork
    };
    assert!(b.capabilities().supports_fork && supports(&spec()));
    f.reject_fork.store(true, Ordering::Relaxed);
    for _ in 0..2 {
        assert_eq!(fork(spec()).await, Err(DriverError::CapabilityUnsupported));
        assert!(!supports(&spec()) && !b.capabilities().supports_fork);
        assert!(
            !b.session_capabilities_for("fixture", Some("work"))
                .unwrap()
                .capabilities
                .supports_fork
        );
        assert!(
            !session
                .handle
                .effective_capabilities()
                .unwrap()
                .supports_fork
        );
    }
    assert_eq!(f.calls.load(Ordering::Relaxed), 1);
    assert_eq!(f.probes.load(Ordering::Relaxed), 0);
    f.reject_fork.store(false, Ordering::Relaxed);
    for other in [
        HarnessLaunchSpec {
            workspace_path: "other".into(),
            ..spec()
        },
        HarnessLaunchSpec {
            root_session_id: Some("other".into()),
            ..spec()
        },
    ] {
        assert!(supports(&other));
        assert_eq!(fork(other).await.unwrap(), "forked");
        assert!(!supports(&spec()));
    }
    let fresh = registry
        .open(spec(), HarnessInitialSessionConfig::default(), None)
        .await
        .unwrap();
    assert!(
        supports(&spec())
            && b.capabilities().supports_fork
            && fresh.handle.effective_capabilities().unwrap().supports_fork
    );
    assert_eq!(fork(spec()).await.unwrap(), "forked");
    assert_eq!(f.calls.load(Ordering::Relaxed), 4);
}

#[tokio::test]
async fn temporary_or_permission_failures_never_deny() {
    let b = Lease::default();
    for e in [
        DriverError::Unauthorized,
        DriverError::InternalUnavailable,
        DriverError::HarnessQuotaExhausted,
    ] {
        assert_eq!(b.record(C::Review, async { Err::<(), _>(e) }).await, Err(e));
        assert!(!b.denied(C::Review));
    }
    b.record(C::Review, async { Ok(()) }).await.unwrap();
}

#[tokio::test]
async fn rootless_open_keeps_workspace_list_denial() {
    let (registry, f) = setup(Some(Declarations::default().with(C::List, D::Negotiated)));
    let b = registry.backend_for("fixture").unwrap();
    let source = HarnessLaunchSpec {
        root_session_id: None,
        ..spec()
    };
    let list = || b.list_external_sessions(source.clone(), None, runtime(&f));
    assert_eq!(list().await.err(), Some(DriverError::CapabilityUnsupported));
    let _opened = registry
        .open(source.clone(), HarnessInitialSessionConfig::default(), None)
        .await
        .unwrap();
    assert_eq!(list().await.err(), Some(DriverError::CapabilityUnsupported));
    assert_eq!(f.probes.load(Ordering::Relaxed), 1);
    assert_eq!(f.calls.load(Ordering::Relaxed), 0);
}

#[tokio::test]
async fn anonymous_opens_keep_independent_handles_and_respect_invalidation() {
    let (registry, f) = setup(Some(Declarations::default().with(C::Review, D::Fixed)));
    f.anonymous.store(true, Ordering::Relaxed);
    let open = || {
        registry.open(
            HarnessLaunchSpec {
                root_session_id: None,
                ..spec()
            },
            HarnessInitialSessionConfig::default(),
            None,
        )
    };
    let (a, b) = tokio::join!(open(), open());
    let (a, b) = (a.unwrap(), b.unwrap());
    assert_eq!(
        a.handle
            .start_review(ReviewTarget::UncommittedChanges)
            .await,
        Err(DriverError::CapabilityUnsupported)
    );
    assert!(!a.handle.effective_capabilities().unwrap().supports_review);
    assert!(b.handle.effective_capabilities().unwrap().supports_review);
    let backend = registry.backend_for("fixture").unwrap();
    let (late, ()) = tokio::join!(biased;open(),async{backend.bump_harness_generation("fixture");});
    assert_eq!(late.err(), Some(DriverError::InternalUnavailable));
}

fn numbered(i: usize) -> HarnessLaunchSpec {
    HarnessLaunchSpec {
        root_session_id: Some(format!("root-{i}")),
        ..spec()
    }
}

#[tokio::test]
async fn capacity_does_not_limit_live_sessions() {
    let (registry, f) = setup(Some(
        Declarations::default()
            .with(C::Resume, D::Fixed)
            .with(C::ForkLatest, D::Fixed),
    ));
    let b = registry.backend_for("fixture").unwrap();
    let mut live = Vec::new();
    for i in 0..1024 {
        live.push(
            registry
                .open(numbered(i), HarnessInitialSessionConfig::default(), None)
                .await
                .unwrap(),
        );
    }
    f.reject_fork.store(true, Ordering::Relaxed);
    let fork = || b.fork_thread(numbered(0), "yes".into(), runtime(&f));
    assert_eq!(fork().await, Err(DriverError::CapabilityUnsupported));
    let extra = registry
        .open(numbered(1024), HarnessInitialSessionConfig::default(), None)
        .await;
    let resumed = b
        .resume_session(numbered(1025), "yes".into(), runtime(&f))
        .await;
    assert_eq!((extra.as_ref().err(), resumed.as_ref().err()), (None, None));
    assert_eq!(f.resumes.load(Ordering::Relaxed), 1);
    assert_eq!(f.created.load(Ordering::Relaxed), 1);
    assert!(
        !live[0]
            .handle
            .effective_capabilities()
            .unwrap()
            .supports_fork
    );
    assert_eq!(fork().await, Err(DriverError::CapabilityUnsupported));
    assert_eq!(f.calls.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn capacity_keeps_inflight_negotiations_singleflight() {
    let (registry, f) = setup(Some(
        Declarations::default().with(C::ForkLatest, D::Negotiated),
    ));
    let b = registry.backend_for("fixture").unwrap();
    let scopes: Vec<_> = (0..1025).map(numbered).collect();
    let ask = |i: usize| b.confirm_operation(&scopes[i], Some("yes"), C::ForkLatest);
    let mut pending = Vec::new();
    for i in 0..scopes.len() {
        // 让调度器补充协作预算，保证每次首次轮询都进入驱动的挂起点。
        tokio::task::yield_now().await;
        let mut request = ask(i);
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        assert!(request.as_mut().poll(&mut cx).is_pending(), "request {i}");
        pending.push(request);
    }
    assert_eq!(f.probes.load(Ordering::Relaxed), 1025);
    let (first, second) = tokio::join!(pending.swap_remove(0), ask(0));
    assert_eq!(first, Ok(Some(true)));
    assert_eq!(second, first);
    assert_eq!(f.probes.load(Ordering::Relaxed), 1025);
    drop(pending);
    assert_eq!(ask(1).await, Ok(Some(true)));
    assert_eq!(f.probes.load(Ordering::Relaxed), 1026);
}
