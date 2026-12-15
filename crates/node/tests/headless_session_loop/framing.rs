//! 有限等待的真实本机分帧、握手和停机时序。
use super::*;
use auriga_protocol::{MAX_CONTROL_FRAME_BYTES, codec::encode_frame_bytes};
use local_pump::{Trace, assert_closed, assert_status, hello, receive, send, send_bytes, status};

async fn check_paused_peer(sample: &str) {
    let tmp = TempTestDir::new("hintg-local-stop");
    let host = std::sync::Arc::new(start_test_host(
        &tmp.sub("data"),
        &tmp.sub("logs"),
        BTreeMap::new(),
    ));
    let mut trace = Trace::new(&host);
    let mut peer = local_pump::connect(&host);
    let data = auriga_protocol::codec::encode_frame_bytes(&local_pump::status("paused")).unwrap();
    let n = match sample {
        "header" => 2,
        "payload" => data.len() - 1,
        "reader" | "normal" => data.len(),
        _ => unreachable!(),
    };
    local_pump::send_bytes(&mut peer, &data[..n]);
    let mut prefix = [0];
    let thread = trace.through(|e| e.2 == "input").await.1;
    if sample == "reader" {
        assert_eq!(
            peer.read_with_timeout(&mut prefix, Duration::from_secs(2))
                .unwrap(),
            Some(1)
        );
    } else if sample == "normal" {
        local_pump::assert_status(&local_pump::receive(&mut peer), "paused");
    } else {
        let offset = if n < 4 { n } else { n - 4 };
        trace
            .through(|(_, tid, stage, count, len)| {
                tid == thread
                    && stage == "segment"
                    && count == offset
                    && len == if n < 4 { 4 } else { data.len() - 4 }
            })
            .await;
    }
    let mut healthy = local_pump::connect(&host);
    local_pump::send(&mut healthy, &local_pump::status("healthy"));
    local_pump::assert_status(&local_pump::receive(&mut healthy), "healthy");
    drop(healthy);
    let t = Instant::now();
    let complete = host
        .shutdown_with_timeout(Duration::from_millis(1500))
        .await
        .is_ok();
    let elapsed = t.elapsed();
    if complete {
        if sample == "reader" {
            local_pump::assert_status(&local_pump::receive_tail(&mut peer, &prefix), "paused");
        }
        local_pump::assert_goodbye(&mut peer);
    }
    let received = t.elapsed();
    drop(peer);
    host.shutdown_with_timeout(Duration::from_secs(5))
        .await
        .unwrap();
    let _lock = DirectoryLock::try_acquire(&host.paths().lock_file, None).unwrap();
    let locked = t.elapsed();
    trace.drain();
    let timeline: Vec<_> = trace
        .events
        .iter()
        .filter(|e| e.2 == "shutdown" || e.1 == thread && matches!(e.2, "write" | "closed"))
        .map(|e| (e.2, e.0.checked_duration_since(t).map(|d| d.as_micros())))
        .collect();
    eprintln!(
        "HINTG-015 {sample} before_drop={complete} timeline_us={timeline:?} stop_us={} received_us={} unlocked_us={}",
        elapsed.as_micros(),
        received.as_micros(),
        locked.as_micros()
    );
    assert!(complete, "停机被仍存活的对端阻塞 {sample}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hintg_015_stop_after_partial_header() {
    check_paused_peer("header").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hintg_015_stop_after_partial_payload() {
    check_paused_peer("payload").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hintg_015_stop_while_peer_has_not_read_the_response() {
    check_paused_peer("reader").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hintg_015_stop_after_normal_response() {
    check_paused_peer("normal").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hintg_015_first_frame_original_deadline_and_invalid_lengths() {
    let tmp = TempTestDir::new("pump-deadline");
    let host = start_test_host(&tmp.sub("data"), &tmp.sub("logs"), BTreeMap::new());
    let mut trace = Trace::new(&host);
    let first = encode_frame_bytes(&hello()).unwrap();
    for size in [0, MAX_CONTROL_FRAME_BYTES + 1] {
        let mut stream = LocalOwnerStream::connect(host.endpoint()).unwrap();
        send_bytes(&mut stream, &u32::try_from(size).unwrap().to_be_bytes());
        assert_closed(&mut stream);
    }
    for cut in [2, first.len() - 1] {
        let mut stream = LocalOwnerStream::connect(host.endpoint()).unwrap();
        send_bytes(&mut stream, &first[..cut]);
        trace
            .through(|e| e.2 == "segment" && e.3 == if cut == 2 { 2 } else { cut - 4 })
            .await;
        drop(stream);
        trace.through(|e| e.2 == "closed").await;
    }
    let start = Instant::now();
    let mut stream = LocalOwnerStream::connect(host.endpoint()).unwrap();
    send_bytes(&mut stream, &first[..2]);
    tokio::time::sleep(Duration::from_secs(3)).await;
    send_bytes(&mut stream, &first[2..first.len() - 1]);
    assert_closed(&mut stream);
    let elapsed = start.elapsed();
    assert!(elapsed >= Duration::from_secs(5) && elapsed < Duration::from_secs(6));
    assert_eq!(host.connection_registry().active_count().await, 0);
    trace.drain();
    assert!(
        !trace
            .events
            .iter()
            .any(|e| matches!(e.2, "input" | "welcome" | "dispatch"))
    );
    eprintln!(
        "HINTG-015 partial hello expired_ms={} admitted=0",
        elapsed.as_millis()
    );
    host.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hintg_015_segmented_hello_and_pipelined_command_obey_original_bounds() {
    let tmp = TempTestDir::new("pump-segmented");
    let host = start_test_host(&tmp.sub("data"), &tmp.sub("logs"), BTreeMap::new());
    let first = encode_frame_bytes(&hello()).unwrap();
    let command = encode_frame_bytes(&status("first")).unwrap();
    for cut in [2, first.len() - 1] {
        let mut trace = Trace::new(&host);
        let mut stream = LocalOwnerStream::connect(host.endpoint()).unwrap();
        send_bytes(&mut stream, &first[..cut]);
        assert_eq!(
            stream
                .read_with_timeout(&mut [0], Duration::from_millis(40))
                .unwrap(),
            None
        );
        assert_eq!(host.connection_registry().active_count().await, 0);
        let split = if cut == 2 { 3 } else { command.len() - 2 };
        send_bytes(&mut stream, &[&first[cut..], &command[..split]].concat());
        assert!(
            matches!(receive(&mut stream),ServerFrame::Welcome{welcome} if welcome.granted_scope==AccessScope::LocalAdmin)
        );
        assert_eq!(
            stream
                .read_with_timeout(&mut [0], Duration::from_millis(40))
                .unwrap(),
            None
        );
        let mut second = encode_frame_bytes(&status("second")).unwrap();
        second.resize(MAX_CONTROL_FRAME_BYTES + 4, b' ');
        second[..4].copy_from_slice(
            &u32::try_from(MAX_CONTROL_FRAME_BYTES)
                .unwrap()
                .to_be_bytes(),
        );
        send_bytes(
            &mut stream,
            &[&command[split..], second.as_slice()].concat(),
        );
        assert_status(&receive(&mut stream), "first");
        assert_status(&receive(&mut stream), "second");
        send(&mut stream, &hello());
        assert_eq!(
            receive(&mut stream),
            ServerFrame::Goodbye {
                reason: DisconnectReason::Unauthorized
            }
        );
        assert_closed(&mut stream);
        trace.through(|e| e.2 == "closed").await;
        assert_eq!(trace.events.iter().filter(|e| e.2 == "input").count(), 4);
        assert_eq!(trace.events.iter().filter(|e| e.2 == "welcome").count(), 1);
        assert_eq!(trace.events.iter().filter(|e| e.2 == "dispatch").count(), 2);
        eprintln!(
            "HINTG-015 hello_cut={cut} command_cut={split} second_payload={} welcome=1 dispatch=2",
            second.len() - 4
        );
    }
    host.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn hintg_015_ten_live_management_round_trips() {
    let tmp = TempTestDir::new("pump-ten");
    let node = start_test_host(&tmp.sub("data"), &tmp.sub("logs"), BTreeMap::new());
    for round in 1..=10 {
        let mut trace = Trace::new(&node);
        let mut stream = LocalOwnerStream::connect(node.endpoint()).unwrap();
        let t = Instant::now();
        let mut client = Vec::new();
        for step in [hello(), status("sample")] {
            let begin = t.elapsed();
            send(&mut stream, &step);
            let reply = receive(&mut stream);
            client.push((begin.as_micros(), t.elapsed().as_micros()));
            if matches!(step, ClientFrame::Hello { .. }) {
                assert!(
                    matches!(reply,ServerFrame::Welcome{welcome} if welcome.granted_scope==AccessScope::LocalAdmin)
                );
            } else {
                assert_status(&reply, "sample");
            }
        }
        drop(stream);
        trace.through(|e| e.2 == "closed").await;
        let by_stage = |stage| {
            trace
                .events
                .iter()
                .filter(|e| e.2 == stage)
                .map(|e| e.0.duration_since(t).as_micros())
                .collect::<Vec<_>>()
        };
        let input = by_stage("input");
        let taken = by_stage("taken");
        let written = by_stage("write");
        let queued = [by_stage("welcome")[0], by_stage("result")[0]];
        assert_eq!([input.len(), taken.len(), written.len()], [2, 2, 2]);
        eprintln!(
            "HINTG-015 round={round} us client={client:?} input={input:?} queued={queued:?} taken={taken:?} written={written:?}"
        );
    }
    node.shutdown().await;
}
