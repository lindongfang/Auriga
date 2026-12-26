//! 启动监督的公开接口验收。各用例独占本测试二进制中的进程级池。
#![cfg(feature = "test-support")]

use auriga_platform::process::{
    ManagedProcessRegistry as Registry, ManagedProcessSpec as Spec, ProcessStdio, ReapState,
    SpawnedManagedProcess,
    spawner::{Admission, Ticket},
};
use std::{
    collections::HashSet,
    io::{BufRead, BufReader, Read, Write},
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

static SERIAL: Mutex<()> = Mutex::new(());
const LIMIT: Duration = Duration::from_secs(30);

fn until<T>(mut check: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + LIMIT;
    loop {
        if let Some(result) = check() {
            return result;
        }
        assert!(Instant::now() < deadline, "监督状态未在期限内收敛");
        thread::sleep(Duration::from_millis(2));
    }
}

fn drained(scope: &Registry) {
    until(|| {
        let s = scope.snapshot();
        assert_eq!((s.failed, s.unknown), (0, 0), "{s:?}");
        s.drained().then_some(())
    });
}

fn receive(ticket: &mut Ticket) -> SpawnedManagedProcess {
    until(|| ticket.take_ready()).expect("接管受管进程")
}

fn fixture(mode: &str) -> Spec {
    let mut spec = Spec::new(std::env::current_exe().unwrap());
    spec.args = ["--exact", "supervised_fixture", "--ignored", "--nocapture"]
        .map(Into::into)
        .into();
    spec.env_overrides
        .insert("AURIGA_TEST_SUPERVISION".into(), mode.into());
    spec.stdin = ProcessStdio::Piped;
    spec.stdout = ProcessStdio::Piped;
    spec.stderr = ProcessStdio::Piped;
    spec
}

#[test]
#[ignore = "仅由受管子进程执行"]
fn supervised_fixture() {
    match std::env::var("AURIGA_TEST_SUPERVISION").as_deref() {
        Ok(mode @ ("echo" | "saturated-retry")) => {
            let mut input = [0];
            std::io::stdin().read_exact(&mut input).unwrap();
            assert_eq!(input, [42]);
            println!("supervision-ack {mode}");
        }
        Ok("leader") => {
            // 故意先于后代退出，由受管组负责回收仍存活且不持有标准流的后代。
            let child = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "supervised_fixture", "--ignored"])
                .env("AURIGA_TEST_SUPERVISION", "descendant")
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .unwrap();
            println!("descendant={}", child.id());
            drop(child);
        }
        Ok("descendant") => thread::sleep(LIMIT * 3),
        _ => panic!("缺少受管夹具模式"),
    }
}

fn output(scope: &Registry, mut proc: SpawnedManagedProcess, has_descendant: bool) -> String {
    assert_eq!(proc.group.wait_timeout(LIMIT).unwrap(), Some(0));
    let pipe = proc.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        // Windows 后代可能继承底层句柄，等 EOF 会把观察点推迟到后代退出。
        for line in BufReader::new(pipe).lines() {
            let line = line.unwrap();
            if line.contains("descendant=") || line.contains("supervision-ack") {
                let _ = tx.send(line);
                break;
            }
        }
    });
    let text = rx.recv_timeout(LIMIT).unwrap();
    if has_descendant {
        let pid: u32 = text
            .split_once("descendant=")
            .unwrap()
            .1
            .lines()
            .next()
            .unwrap()
            .parse()
            .unwrap();
        assert!(scope.is_pid_managed(pid));
        assert_eq!(scope.snapshot().registered, 1);
        assert_eq!(proc.group.reap_state(), ReapState::Active);
    }
    proc.group.terminate_and_wait(LIMIT).unwrap();
    assert_eq!(proc.group.reap_state(), ReapState::Confirmed);
    proc.group.terminate_and_wait(LIMIT).unwrap();
    text
}

fn check_echo(scope: &Registry, mut proc: SpawnedManagedProcess) -> String {
    assert!(scope.is_pid_managed(proc.group.pid()));
    assert_eq!(proc.group.try_wait().unwrap(), None);
    assert!(proc.stderr.is_some());
    proc.stdin.take().unwrap().write_all(&[42]).unwrap();
    let line = output(scope, proc, false);
    assert!(line.contains("supervision-ack"));
    line
}

// 屏障通道随测试栈展开自动断开，钩子超时也会退出。线程内的异常由池捕获，
// 因此由测试线程验证进入、放行和实际结果，不能只在钩子里断言。
fn parked(scope: &Arc<Registry>, spec: Spec) -> (Ticket, mpsc::Sender<()>, thread::ThreadId) {
    let (entered, observed) = mpsc::channel();
    let (release, gate) = mpsc::channel();
    let ticket = scope
        .submit_instrumented(
            spec,
            Box::new(move || {
                entered.send(thread::current().id()).unwrap();
                gate.recv_timeout(LIMIT).unwrap();
            }),
        )
        .unwrap();
    (ticket, release, observed.recv_timeout(LIMIT).unwrap())
}

#[test]
fn plat_101_creator_outlives_submitter_and_recovers_from_hook_panic() {
    let _guard = SERIAL.lock().unwrap();
    let scope = Registry::new();
    let submitter = Arc::clone(&scope);
    let (proc, creator) = thread::spawn(move || {
        let (mut ticket, release, id) = parked(&submitter, fixture("echo"));
        release.send(()).unwrap();
        (receive(&mut ticket), id)
    })
    .join()
    .unwrap();

    let (ids, observed) = mpsc::channel();
    let mut gates = Vec::new();
    for _ in 0..4 {
        let ids = ids.clone();
        let (release, gate) = mpsc::channel();
        let ticket = scope
            .submit_instrumented(
                fixture("echo"),
                Box::new(move || {
                    ids.send(thread::current().id()).unwrap();
                    gate.recv_timeout(LIMIT).unwrap();
                    panic!("模拟单次创建异常");
                }),
            )
            .unwrap();
        gates.push((ticket, release));
    }
    let before: HashSet<_> = (0..4)
        .map(|_| observed.recv_timeout(LIMIT).unwrap())
        .collect();
    assert_eq!(before.len(), 4);
    assert!(before.contains(&creator));
    for (mut ticket, release) in gates {
        release.send(()).unwrap();
        assert!(until(|| ticket.take_ready()).is_err());
    }
    let next: Vec<_> = (0..4).map(|_| parked(&scope, fixture("echo"))).collect();
    assert_eq!(before, next.iter().map(|p| p.2).collect());
    for (ticket, release, _) in next {
        drop(ticket);
        release.send(()).unwrap();
    }
    check_echo(&scope, proc);
    drained(&scope);
}

#[test]
fn plat_102_queued_cancellation_does_not_create_a_65th_permit() {
    let _guard = SERIAL.lock().unwrap();
    let scope = Registry::new();
    let mut creators: Vec<_> = (0..4).map(|_| parked(&scope, fixture("echo"))).collect();
    let (started, unexpected) = mpsc::channel();
    let mut queue: Vec<_> = (0..59)
        .map(|_| {
            let started = started.clone();
            scope
                .submit_instrumented(
                    fixture("echo"),
                    Box::new(move || {
                        started.send(()).unwrap();
                    }),
                )
                .unwrap()
        })
        .collect();
    // 4 条创建线程与 59 件排队已占位，四位提交者只能有一位获准。
    let (at_gate, arrived) = mpsc::channel();
    let (result, submitted) = mpsc::channel();
    let mut gates = Vec::new();
    for _ in 0..4 {
        let scope = Arc::clone(&scope);
        let (trigger, wait) = mpsc::channel();
        let at_gate = at_gate.clone();
        let result = result.clone();
        let started = started.clone();
        gates.push(trigger);
        thread::spawn(move || {
            at_gate.send(()).unwrap();
            wait.recv_timeout(LIMIT).unwrap();
            let request = scope.submit_instrumented(
                fixture("echo"),
                Box::new(move || {
                    started.send(()).unwrap();
                }),
            );
            let _ = result.send(request);
        });
    }
    for _ in 0..4 {
        arrived.recv_timeout(LIMIT).unwrap();
    }
    for trigger in gates {
        trigger.send(()).unwrap();
    }
    for _ in 0..4 {
        match submitted.recv_timeout(LIMIT).unwrap() {
            Ok(ticket) => queue.push(ticket),
            Err((Admission::Busy, _)) => {}
            Err((reason, _)) => panic!("非容量原因拒绝提交：{reason:?}"),
        }
    }
    assert_eq!(queue.len(), 60);
    drop(started);
    let (first, release, _) = creators.pop().unwrap();
    drop(first);
    drop(queue.pop());
    let s = scope.snapshot();
    assert_eq!(
        (s.creating, s.queued, s.blocked),
        (4, 60, Some(Admission::Busy))
    );
    let Err((Admission::Busy, returned)) = scope.submit(fixture("echo")) else {
        panic!("第 65 件未被退还");
    };
    drop(queue);
    assert_eq!(scope.snapshot().queued, 60);
    release.send(()).unwrap();
    until(|| (scope.snapshot().queued == 0).then_some(()));
    assert_eq!(
        unexpected.recv_timeout(LIMIT),
        Err(mpsc::RecvTimeoutError::Disconnected)
    );
    let mut retry = scope.submit(*returned).unwrap();
    check_echo(&scope, receive(&mut retry));
    assert_eq!(scope.snapshot().creating, 3);
    for (ticket, release, _) in creators {
        drop(ticket);
        release.send(()).unwrap();
    }
    drained(&scope);
}

#[test]
fn plat_103_daem_102_close_only_retires_unclaimed_work_of_its_own_scope() {
    let _guard = SERIAL.lock().unwrap();
    let a = Registry::new();
    let b = Registry::new();
    let active_a = receive(&mut a.submit(fixture("echo")).unwrap());
    let active_b = receive(&mut b.submit(fixture("echo")).unwrap());
    let mut ready = a.submit(fixture("echo")).unwrap();
    until(|| (a.snapshot().ready == 1).then_some(()));
    let (mut late, resume_a, _) = parked(&a, fixture("echo"));
    let (mut ongoing, resume_b, _) = parked(&b, fixture("echo"));
    a.close_scope();
    assert!(matches!(
        a.submit(fixture("echo")),
        Err((Admission::Closed, _))
    ));
    assert!(matches!(
        ready.take_ready(),
        Some(Err(auriga_platform::process::LaunchFault::ScopeClosed))
    ));
    resume_a.send(()).unwrap();
    check_echo(&a, active_a);
    drained(&a);
    assert!(matches!(
        late.take_ready(),
        Some(Err(auriga_platform::process::LaunchFault::ScopeClosed))
    ));
    assert_eq!((b.snapshot().creating, b.snapshot().registered), (1, 1));
    check_echo(&b, active_b);
    check_echo(&b, receive(&mut b.submit(fixture("echo")).unwrap()));
    resume_b.send(()).unwrap();
    check_echo(&b, receive(&mut ongoing));
    drained(&b);
}

fn queued_with_probes(scope: &Arc<Registry>) -> (Vec<Ticket>, Arc<std::sync::atomic::AtomicUsize>) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let queued_starts = Arc::new(AtomicUsize::new(0));
    let queued: Vec<_> = (0..60)
        .map(|_| {
            let starts = queued_starts.clone();
            scope
                .submit_instrumented(
                    fixture("echo"),
                    Box::new(move || {
                        starts.fetch_add(1, Ordering::Release);
                    }),
                )
                .unwrap()
        })
        .collect();
    (queued, queued_starts)
}

fn check_closed_capacity(a: &Arc<Registry>, b: &Arc<Registry>) {
    let closed = a.snapshot();
    assert_eq!(
        (closed.creating, closed.queued, closed.blocked),
        (4, 60, Some(Admission::Closed))
    );
    // 另一枚探针验证取消不提前归还容量。原始请求要等到有余量才重投。
    assert!(matches!(
        b.submit(fixture("echo")),
        Err((Admission::Busy, _))
    ));
    let other = b.snapshot();
    assert_eq!(
        (
            other.creating,
            other.queued,
            other.registered,
            other.blocked
        ),
        (0, 0, 1, Some(Admission::Busy))
    );
}

#[test]
fn hintg_003_saturated_close_preserves_both_the_live_pipe_and_the_returned_request() {
    use auriga_platform::process::{LaunchFault, spawner::Outcome};
    use std::sync::atomic::{AtomicUsize, Ordering};

    let _guard = SERIAL.lock().unwrap();
    let a = Registry::new();
    let b = Registry::new();
    let made_a = Arc::new(AtomicUsize::new(0));
    let made_b = Arc::new(AtomicUsize::new(0));
    assert!(a.observe_creations(Arc::new(()), made_a.clone()));
    assert!(b.observe_creations(Arc::new(()), made_b.clone()));
    let mut first = b.submit(fixture("echo")).unwrap();
    let live = receive(&mut first);
    assert_eq!(first.outcome(), Outcome::Taken);

    let mut creators: Vec<_> = (0..4).map(|_| parked(&a, fixture("echo"))).collect();
    assert_eq!(
        creators.iter().map(|x| x.2).collect::<HashSet<_>>().len(),
        4
    );
    let (mut queued, queued_starts) = queued_with_probes(&a);
    let full = a.snapshot();
    assert_eq!(
        (full.creating, full.queued, full.blocked),
        (4, 60, Some(Admission::Busy))
    );
    assert_eq!(b.snapshot().registered, 1);
    let Err((Admission::Busy, retry)) = b.submit(fixture("saturated-retry")) else {
        panic!("B 的第 65 件请求必须原样退还");
    };
    assert_eq!(
        retry.env_overrides["AURIGA_TEST_SUPERVISION"],
        "saturated-retry"
    );
    a.close_scope();
    assert!(matches!(
        a.submit(fixture("echo")),
        Err((Admission::Closed, _))
    ));
    check_closed_capacity(&a, &b);
    assert_eq!(made_b.load(Ordering::Acquire), 1);
    assert!(b.is_pid_managed(live.group.pid()));
    assert!(check_echo(&b, live).ends_with("ack echo"));
    assert_eq!(made_a.load(Ordering::Acquire), 0);

    let (mut late, release, _) = creators.pop().unwrap();
    release.send(()).unwrap();
    until(|| (a.snapshot().queued == 0 && b.snapshot().blocked.is_none()).then_some(()));
    assert_eq!(a.snapshot().creating, 3);
    for ticket in &mut queued {
        assert_eq!(ticket.outcome(), Outcome::NotStarted);
        assert!(matches!(
            ticket.take_ready(),
            Some(Err(LaunchFault::ScopeClosed))
        ));
    }
    assert_eq!(queued_starts.load(Ordering::Acquire), 0);
    let mut again = b.submit(*retry).unwrap();
    let second = receive(&mut again);
    assert_eq!(again.outcome(), Outcome::Taken);
    assert_eq!(b.snapshot().registered, 1);
    assert!(check_echo(&b, second).ends_with("ack saturated-retry"));
    assert_eq!(made_b.load(Ordering::Acquire), 2);
    assert_eq!(a.snapshot().creating, 3);

    for (_, gate, _) in &creators {
        gate.send(()).unwrap();
    }
    drained(&a);
    let mut reclaimed = 0;
    for ticket in std::iter::once(&mut late).chain(creators.iter_mut().map(|x| &mut x.0)) {
        assert_eq!(ticket.outcome(), Outcome::Reclaimed);
        reclaimed += 1;
        assert!(matches!(
            ticket.take_ready(),
            Some(Err(LaunchFault::ScopeClosed))
        ));
    }
    assert_eq!(made_a.load(Ordering::Acquire), 4);
    assert_eq!(queued_starts.load(Ordering::Acquire), 0);
    b.close_scope();
    drained(&b);
    assert_eq!(made_b.load(Ordering::Acquire), 2);
    eprintln!(
        "HINTG-003 A created={} reclaimed={reclaimed} queued={} started_from_queue={} B created={} drained={}",
        made_a.load(Ordering::Acquire),
        queued.len(),
        queued_starts.load(Ordering::Acquire),
        made_b.load(Ordering::Acquire),
        a.snapshot().drained() && b.snapshot().drained()
    );
}

#[test]
fn plat_104_handoff_is_shared_and_independent_of_start_permits() {
    let _guard = SERIAL.lock().unwrap();
    let a = Registry::new();
    let b = Registry::new();
    let mut spec = Spec::new(std::env::current_exe().unwrap());
    spec.args.push("--list".into());
    let mut tickets = Vec::new();
    for batch in 1..=2 {
        tickets.extend((0..64).map(|_| a.submit(spec.clone()).unwrap()));
        until(|| (a.snapshot().ready == batch * 64).then_some(()));
    }
    let s = a.snapshot();
    assert_eq!((s.queued, s.creating, s.registered), (0, 0, 128));
    assert!(b.snapshot().drained());
    assert!(matches!(b.submit(spec.clone()), Err((Admission::Busy, _))));
    let claimed = receive(&mut tickets.pop().unwrap());
    assert_eq!(a.snapshot().registered, 128);
    let extra = b.submit(spec.clone()).unwrap();
    until(|| (b.snapshot().ready == 1).then_some(()));
    assert!(matches!(a.submit(spec.clone()), Err((Admission::Busy, _))));
    drop(extra);
    drained(&b);
    assert_eq!(a.snapshot().blocked, None);
    let mut claimed_groups = vec![claimed];
    claimed_groups.extend(tickets.iter_mut().map(receive));
    assert_eq!((a.snapshot().ready, a.snapshot().registered), (0, 128));
    claimed_groups.push(receive(&mut a.submit(spec).unwrap()));
    assert_eq!(a.snapshot().registered, 129);
    for mut proc in claimed_groups {
        assert_eq!(proc.group.wait_timeout(LIMIT).unwrap(), Some(0));
        until(|| {
            proc.group.wait_timeout(Duration::ZERO).unwrap();
            (proc.group.reap_state() == ReapState::Confirmed).then_some(())
        });
    }
    drained(&a);
}

#[test]
fn plat_105_leader_exit_does_not_confirm_group_drain() {
    let _guard = SERIAL.lock().unwrap();
    let scope = Registry::new();
    let proc = receive(&mut scope.submit(fixture("leader")).unwrap());
    let text = output(&scope, proc, true);
    assert!(text.contains("descendant="));
    drained(&scope);
}

#[test]
fn cancelled_ticket_records_reclamation_and_claim_is_final() {
    use auriga_platform::process::spawner::Outcome;
    let _guard = SERIAL.lock().unwrap();
    let scope = Registry::new();
    let (mut ticket, release, _) = parked(&scope, fixture("echo"));
    ticket.cancel();
    assert_eq!(ticket.outcome(), Outcome::Pending);
    release.send(()).unwrap();
    drained(&scope);
    assert_eq!(ticket.outcome(), Outcome::Reclaimed);
    assert!(matches!(ticket.take_ready(), Some(Err(_))));
    let mut next = scope.submit(fixture("echo")).unwrap();
    let proc = receive(&mut next);
    next.cancel();
    assert_eq!(next.outcome(), Outcome::Taken);
    check_echo(&scope, proc);
    drained(&scope);
}
