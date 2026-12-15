//! Codex 共享守护的实收比较。PID 和每个进程的请求号分别归一化。
use super::*;
use auriga_platform::process::spawner::Snapshot as RegistrySnapshot;
use support::process_identity::{self, Launch, Snapshot};

pub(super) fn launches(meta: &Path) -> Vec<Launch> {
    let pids = codex_launches(meta);
    let actual = fs::read_to_string(meta).unwrap();
    let created = actual
        .lines()
        .filter_map(|s| s.strip_prefix("CREATED="))
        .collect::<Vec<_>>()
        .join("\n");
    let launches = process_identity::pair_launches(&pids, &created);
    assert_eq!(
        actual.lines().filter(|s| *s == "ENV_MATCH=true").count(),
        launches.len()
    );
    launches
}

pub(super) fn live(host: &HeadlessHost, launch: Launch) {
    assert_eq!(host.process_registry().snapshot().registered, 1);
    assert!(host.process_registry().is_pid_managed(launch.pid));
    assert!(Snapshot::read(&[launch]).unwrap().confirms(launch));
}

pub(super) fn reaped(host: &HeadlessHost, expected: &[Launch]) {
    let snapshot = Snapshot::read(expected).unwrap();
    assert!(snapshot.remaining(expected).is_empty());
    assert!(
        !snapshot
            .pids()
            .any(|pid| host.process_registry().is_pid_managed(pid))
    );
    assert!(empty(host.process_registry().snapshot()));
    process_identity::report("DREG-006 shared", expected);
}

pub(super) fn checked_calls(meta: &Path, wire: &Path, capacity: bool) -> Vec<(usize, Value)> {
    let processes = launches(meta);
    let expected = codex_requests(wire);
    let raw = fs::read_to_string(wire.with_extension("raw")).unwrap();
    assert!(raw.ends_with('\n'));
    let mut ids = vec![std::collections::BTreeSet::new(); processes.len()];
    let mut actual = Vec::new();
    let mut evicted = Vec::new();
    for (index, line) in raw.lines().enumerate() {
        let (pid, body) = line.split_once('\t').unwrap();
        let pid = pid.parse::<u32>().unwrap();
        let mut rpc: Value = serde_json::from_str(body).unwrap();
        assert!(
            rpc.eq(&expected[index]),
            "raw request and parsed observation differ"
        );
        if rpc["method"] == "initialize" {
            actual.push(Vec::new());
        }
        let n = actual.len() - 1;
        assert_eq!(processes[n].pid, pid);
        if let Some(id) = rpc["id"].as_u64() {
            assert!(ids[n].insert(id), "request ID reused");
            rpc["id"] = json!(0);
        }
        if rpc["method"] == "thread/unsubscribe" {
            evicted.push((n, rpc));
        } else {
            actual[n].push((n, rpc));
        }
    }
    assert_eq!(actual.len(), processes.len());
    assert_eq!(raw.lines().count(), expected.len());
    assert_eq!(evicted.len(), if capacity { 3 } else { 1 });
    let count = |name: &str| expected.iter().filter(|v| v["method"] == name).count();
    assert_eq!(count("initialize"), processes.len());
    assert_eq!(count("initialized"), processes.len());
    assert_eq!(count("thread/start"), if capacity { 10 } else { 1 });
    assert_eq!(count("turn/start"), if capacity { 12 } else { 2 });
    assert_eq!(count("thread/list"), usize::from(capacity));
    assert_eq!(count("thread/resume"), 1);
    assert_eq!(count("turn/interrupt"), 0);
    assert_eq!(expected.len(), if capacity { 41 } else { 11 });
    assert_eq!(count("model/list"), if capacity { 11 } else { 2 });
    for per_process in &actual {
        let (_, init) = &per_process[0];
        assert!(init["params"].eq(&json!({"clientInfo":{"name":"auriga","title":"Auriga","version":env!("CARGO_PKG_VERSION")},"capabilities":{"experimentalApi":false}})));
        assert_eq!(per_process[1].1, json!({"method":"initialized"}));
    }
    if capacity {
        let response = expected.last().unwrap();
        assert_eq!(response["result"], json!({"decision":"accept"}));
        assert!(
            response["id"]
                .as_str()
                .is_some_and(|id| id.starts_with("swap-appr-"))
        );
    }
    eprintln!(
        "DREG-006 capacity={capacity} processes={} frames={} handshake={} model_queries={} evictions={}",
        processes.len(),
        expected.len(),
        count("initialize"),
        count("model/list"),
        evicted.len()
    );
    // 跨根注销允许在对应建连后与另一个回合交错，调用方逐个窗口核实目标和相对位置。
    actual.into_iter().flatten().chain(evicted).collect()
}

// 测试专用超时。预先划定原期限及从干预时重新起算的窗口，二者必须互不重叠。
const THREAD: Duration = Duration::from_secs(4);
const DAEMON: Duration = Duration::from_secs(5);
const MARGIN: Duration = Duration::from_millis(650);

async fn at(start: Instant, offset: Duration) {
    tokio::time::sleep_until((start + offset).into()).await;
}

fn check_window(
    managed: bool,
    phase: &str,
    origin: Instant,
    start: Instant,
    period: Duration,
    changed: Duration,
    observed: Duration,
) {
    let elapsed = start.elapsed();
    eprintln!(
        "DREG-006 managed={managed} phase={phase} start_ms={} period_ms={} margin_ms={} intervened_ms={} observed_live_ms={} reaped_ms={}",
        start.duration_since(origin).as_millis(),
        period.as_millis(),
        MARGIN.as_millis(),
        changed.as_millis(),
        observed.as_millis(),
        elapsed.as_millis()
    );
    assert!(
        changed > 2 * MARGIN && changed < observed && observed < period,
        "timing inconclusive, repeat in a quiet environment"
    );
    assert!(
        elapsed.abs_diff(period) <= MARGIN,
        "outside original idle period"
    );
    assert!(elapsed + MARGIN < period + changed, "idle period restarted");
}

fn empty(state: RegistrySnapshot) -> bool {
    state.registered == 0 && state.resources == 0 && state.drained()
}

async fn wait_for_reclaim(host: &HeadlessHost, original: Launch, start: Instant, managed: bool) {
    let (mut exit, mut clear) = (None, None);
    loop {
        if exit.is_none()
            && Snapshot::read(&[original])
                .unwrap()
                .remaining(&[original])
                .is_empty()
        {
            exit = Some(start.elapsed());
        }
        let state = host.process_registry().snapshot();
        if empty(state) {
            assert!(!host.process_registry().is_pid_managed(original.pid));
            clear.get_or_insert_with(|| start.elapsed());
        } else {
            assert!(
                clear.is_none(),
                "registration returned without a wake request"
            );
        }
        if let (Some(exited), Some(cleared)) = (exit, clear) {
            eprintln!(
                "DREG-006 managed={managed} exit_ms={} clear_ms={} registered={} resources={} drained={}",
                exited.as_millis(),
                cleared.as_millis(),
                state.registered,
                state.resources,
                state.drained()
            );
            for elapsed in [exited, cleared] {
                assert!(elapsed.abs_diff(DAEMON) <= MARGIN);
            }
            assert!(!empty(RegistrySnapshot {
                registered: 1,
                ..state
            }));
            assert!(!empty(RegistrySnapshot {
                resources: 1,
                ..state
            }));
            return;
        }
        assert!(
            start.elapsed() <= DAEMON + MARGIN,
            "reclaim incomplete: {exit:?} {clear:?} {state:?}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn intervene(
    host: &HeadlessHost,
    tmp: &TempTestDir,
    traffic: &mut Traffic,
    sid: &str,
    cursor: StreamResumeCursor,
    wire: &Path,
    reopen: bool,
) {
    let n = codex_requests(wire).len();
    let mut reader = InProcessProtocolClient::connect_local_owner(host).await;
    browse(&mut reader, "view", sid, Some(cursor), wire, n).await;
    let summary = reader.read_summary(sid).await;
    assert!(!summary.is_running);
    let ops = if reopen {
        [Op::Enable, Op::Grant]
    } else {
        [Op::Revoke, Op::Disable]
    };
    for op in ops {
        traffic.change(host, tmp, op).await;
    }
    leave(&mut reader, "view").await;
    drop(reader);
    assert_eq!(codex_requests(wire).len(), n);
}

async fn under_capacity(work: &Path, managed: bool) -> Vec<(usize, Value)> {
    let tmp = TempTestDir::new("dreg-idle");
    let (mut cfg, _, _) = base_host_config(&tmp, "idle");
    let meta = tmp.sub("meta");
    let wire = tmp.sub("wire.jsonl");
    register_tiered_codex(&mut cfg, &wire, &meta, false);
    cfg.shared_server_idle_reclaim_override = Some(THREAD);
    cfg.shared_daemon_idle_sleep_timeout = SharedDaemonIdleSleepOverride::After(DAEMON);
    let ready = Ready::observe();
    let host = HeadlessHost::start(cfg).unwrap();
    assert_eq!(
        host.harness_adapter().inspect_native_lifecycle("codex"),
        auriga_harness_api::NativeLifecycle::SharedServer
    );
    assert_eq!(
        host.harness_adapter()
            .shared_daemon_idle_sleep_timeout("codex"),
        Some(DAEMON)
    );
    let mut traffic = Traffic::start(&host, &tmp, managed, &ready).await;
    let mut c = InProcessProtocolClient::connect_local_owner(&host).await;
    let sid = create_session(&mut c, work, "codex", None, None).await;
    let zero = Instant::now();
    let (out, cursor) = send_prompt_and_collect_with_cursor(&mut c, &sid, "  first\n  ").await;
    let turn = Instant::now();
    let thread = thread_id(&host, &sid);
    let cwd = canonicalize_workspace_path(work).unwrap();
    let calls = codex_requests(&wire);
    assert_codex_turn(
        &calls,
        Some(("thread/start", json!({"cwd":cwd}))),
        &thread,
        "  first\n  ",
        None,
    );
    traffic.completed(&host, &tmp).await;
    let original = launches(&meta)[0];
    assert_eq!(extract_swap_pid(&out), original.pid.to_string());
    at(turn, THREAD / 2).await;
    let action = turn.elapsed();
    intervene(&host, &tmp, &mut traffic, &sid, cursor, &wire, false).await;
    at(turn, THREAD.checked_sub(MARGIN).unwrap()).await;
    let observed = turn.elapsed();
    assert_eq!(active_session_count(&mut c).await, 1);
    assert_eq!(codex_requests(&wire).len(), calls.len());
    live(&host, original);
    wait_unsubscribed(&wire, &thread).await;
    wait_active_sessions_eq(&mut c, 0).await;
    let drained = Instant::now();
    check_window(managed, "thread", zero, turn, THREAD, action, observed);
    let idle = codex_requests(&wire);
    assert_eq!(idle.len(), calls.len() + 1);
    assert_eq!(idle.last().unwrap()["method"], "thread/unsubscribe");
    live(&host, original);

    at(drained, DAEMON / 2).await;
    let action = drained.elapsed();
    intervene(&host, &tmp, &mut traffic, &sid, cursor, &wire, true).await;
    at(drained, DAEMON.checked_sub(MARGIN).unwrap()).await;
    let observed = drained.elapsed();
    live(&host, original);
    assert_eq!(codex_requests(&wire).len(), idle.len());
    wait_for_reclaim(&host, original, drained, managed).await;
    check_window(managed, "daemon", zero, drained, DAEMON, action, observed);
    reaped(&host, &[original]);
    browse(
        &mut c,
        "explicit-wake",
        &sid,
        Some(cursor),
        &wire,
        idle.len(),
    )
    .await;
    assert_eq!(launches(&meta), [original]);
    reaped(&host, &[original]);
    let (out, next) = send_prompt_and_collect_with_cursor(&mut c, &sid, "  resumed\n  ").await;
    assert_eq!(next.generation, cursor.generation);
    assert!(next.last_event_seq > cursor.last_event_seq);
    traffic.completed(&host, &tmp).await;
    assert_eq!(traffic.count(), if managed { 2 } else { 0 });
    let pids = launches(&meta);
    assert_eq!(pids.len(), 2);
    let child = pids[1];
    assert_eq!(extract_swap_pid(&out), child.pid.to_string());
    live(&host, child);
    assert_codex_turn(
        &codex_requests(&wire)[idle.len()..],
        Some(("thread/resume", json!({"threadId":thread,"cwd":cwd}))),
        &thread,
        "  resumed\n  ",
        None,
    );
    let recorded = checked_calls(&meta, &wire, false);
    drop((traffic, c));
    host.shutdown().await;
    reaped(&host, &pids);
    recorded
}

#[tokio::test]
async fn dreg_006_shared_thread_idle_and_daemon_sleep_keep_their_original_deadlines() {
    let tmp = TempTestDir::new("dreg-shared");
    let work = tmp.sub("ws");
    fs::create_dir(&work).unwrap();
    let before = under_capacity(&work, false).await;
    let after = under_capacity(&work, true).await;
    assert!(after.eq(&before), "idle path requests changed");
}
