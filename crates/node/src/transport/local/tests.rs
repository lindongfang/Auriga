use super::*;
use auriga_platform::ipc::{LocalOwnerEndpoint, LocalOwnerListener, read_exact_with_timeout};
use auriga_platform::process::ManagedProcessRegistry;
use auriga_protocol::DisconnectReason;
use std::sync::atomic::AtomicBool;

const WAIT: Duration = Duration::from_secs(3);

fn pair() -> (LocalOwnerStream, LocalOwnerStream) {
    let tag = format!(
        "pump-{:016x}",
        auriga_platform::random::generate_host_boot_id().unwrap()
    );
    let endpoint = LocalOwnerEndpoint::from_tag(&tag).unwrap();
    let mut listener =
        LocalOwnerListener::bind(endpoint.clone(), ManagedProcessRegistry::new()).unwrap();
    let client = LocalOwnerStream::connect(&endpoint).unwrap();
    let (server, _) = listener.accept().unwrap();
    (server, client)
}

fn send(stream: &mut LocalOwnerStream, bytes: &[u8]) {
    stream
        .write_client_until(bytes, Instant::now() + WAIT, &AtomicBool::new(false))
        .unwrap();
}

fn request(id: &str) -> ClientFrame {
    ClientFrame::Unsubscribe {
        subscription_id: id.into(),
    }
}

#[test]
fn hintg_015_lengths_checked_before_allocation_and_exact_limit_decodes_once() {
    for len in [0, MAX_CONTROL_FRAME_BYTES + 1] {
        let (mut server, mut client) = pair();
        let (tx, mut rx) = mpsc::channel(64);
        let mut input = Incoming::default();
        send(&mut client, &u32::try_from(len).unwrap().to_be_bytes());
        assert_eq!(
            input.advance(&mut server, &tx, WAIT).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert_eq!(input.body.capacity(), 0);
        assert!(rx.try_recv().is_err());
    }

    let (mut server, mut client) = pair();
    let (tx, mut rx) = mpsc::channel(64);
    let mut input = Incoming::default();
    let n = MAX_CONTROL_FRAME_BYTES - serde_json::to_vec(&request("")).unwrap().len();
    let frame = encode_frame_bytes(&request(&"a".repeat(n))).unwrap();
    assert_eq!(frame.len(), MAX_CONTROL_FRAME_BYTES + 4);
    let sender = thread::spawn(move || send(&mut client, &frame));
    let limit = Instant::now() + WAIT;
    while rx.is_empty() {
        assert!(Instant::now() < limit);
        input.advance(&mut server, &tx, WAIT).unwrap();
    }
    sender.join().unwrap();
    assert!(
        matches!(rx.try_recv(),Ok(ClientFrame::Unsubscribe{subscription_id}) if subscription_id=="a".repeat(n))
    );
    assert!(rx.try_recv().is_err());
    assert!(input.body.is_empty());
}

#[test]
fn hintg_015_partial_header_and_body_never_deliver_early_or_after_eof() {
    let frame = encode_frame_bytes(&request("paused")).unwrap();
    for cut in [1, 2, 3, 4, 5, frame.len() - 1] {
        let (mut server, mut client) = pair();
        let (tx, mut rx) = mpsc::channel(64);
        let mut input = Incoming::default();
        send(&mut client, &frame[..cut]);
        assert!(input.advance(&mut server, &tx, WAIT).unwrap());
        if cut > 4 {
            assert!(input.advance(&mut server, &tx, WAIT).unwrap());
        }
        assert_eq!(input.filled, if cut < 4 { cut } else { cut - 4 });
        assert!(!input.advance(&mut server, &tx, Duration::ZERO).unwrap());
        assert!(rx.try_recv().is_err());
        drop(client);
        assert!(input.advance(&mut server, &tx, WAIT).is_err());
        assert!(rx.try_recv().is_err());
    }
}

#[test]
fn hintg_015_full_input_keeps_only_current_frame_and_resumes_in_order() {
    let (mut server, mut client) = pair();
    let (tx, mut rx) = mpsc::channel(64);
    let mut input = Incoming::default();
    for n in 1..=64 {
        tx.try_send(request(&n.to_string())).unwrap();
    }
    let mut two = encode_frame_bytes(&request("65")).unwrap();
    two.extend(encode_frame_bytes(&request("66")).unwrap());
    send(&mut client, &two);
    for _ in 0..2 {
        assert!(input.advance(&mut server, &tx, WAIT).unwrap());
    }
    assert_eq!(rx.len(), 64);
    assert!(!input.advance(&mut server, &tx, WAIT).unwrap());
    assert!(
        matches!(&input.pending,Some(ClientFrame::Unsubscribe{subscription_id}) if subscription_id=="65")
    );
    assert_eq!(input.filled, 0);
    for n in 1..=64 {
        assert!(
            matches!(rx.try_recv(),Ok(ClientFrame::Unsubscribe{subscription_id}) if subscription_id==n.to_string())
        );
    }
    for _ in 0..3 {
        assert!(input.advance(&mut server, &tx, WAIT).unwrap());
    }
    for n in ["65", "66"] {
        assert!(
            matches!(rx.try_recv(),Ok(ClientFrame::Unsubscribe{subscription_id}) if subscription_id==n)
        );
    }
    assert!(rx.try_recv().is_err());
}

#[test]
fn hintg_015_wake_before_and_during_wait_spurious_and_sender_close() {
    for early in [true, false] {
        let (server, mut client) = pair();
        let (tx, _rx) = mpsc::channel(64);
        let (out, out_rx) = mpsc::channel(256);
        let (finish, done) = std::sync::mpsc::channel();
        let msg = ServerFrame::SubscriptionClosed {
            subscription_id: "response".into(),
            reason: auriga_protocol::SubscriptionCloseReason::Unsubscribed,
        };
        let bytes = encode_frame_bytes(&msg).unwrap();
        if early {
            out.try_send(msg.clone()).unwrap();
        }
        let run = thread::spawn(move || {
            pump_local_owner_stream(
                server,
                &tx,
                out_rx,
                || None,
                #[cfg(feature = "test-support")]
                |_, _, _, _| {},
            );
            finish.send(()).unwrap();
        });
        if !early {
            for _ in 0..3 {
                run.thread().unpark();
                assert_eq!(
                    client
                        .read_with_timeout(&mut [0], Duration::from_millis(8))
                        .unwrap(),
                    None
                );
            }
            out.try_send(msg).unwrap();
        }
        let mut read = vec![0; bytes.len()];
        read_exact_with_timeout(&mut client, &mut read, WAIT, &AtomicBool::new(false)).unwrap();
        assert_eq!(read, bytes);
        drop(out);
        done.recv_timeout(WAIT).unwrap();
        run.join().unwrap();
        assert_eq!(client.read_with_timeout(&mut [0], WAIT).unwrap(), Some(0));
    }
}

#[test]
fn hintg_015_shutdown_budget_can_expire_after_dequeue_before_first_write() {
    let (server, mut client) = pair();
    let (tx, _rx) = mpsc::channel(64);
    let (out, out_rx) = mpsc::channel(1);
    out.try_send(ServerFrame::Goodbye {
        reason: DisconnectReason::HostShutdown,
    })
    .unwrap();
    assert_eq!(out.capacity(), 0);
    // 取帧归还槽位时模拟线程被挂起，恢复执行时停机预算已经耗尽。
    let expired = Instant::now();
    pump_local_owner_stream(
        server,
        &tx,
        out_rx,
        || (out.capacity() == 1).then_some(expired),
        #[cfg(feature = "test-support")]
        |_, _, _, _| {},
    );
    assert!(out.is_closed());
    assert_eq!(client.read_with_timeout(&mut [0], WAIT).unwrap(), Some(0));
}

#[test]
fn hintg_015_full_input_allows_output_and_shutdown_without_consumer() {
    let (server, mut client) = pair();
    let (tx, rx) = mpsc::channel(64);
    for _ in 0..64 {
        tx.try_send(request("queued")).unwrap();
    }
    let (out, out_rx) = mpsc::channel(256);
    let end = Arc::new(std::sync::OnceLock::new());
    let clock = Arc::clone(&end);
    let run = thread::spawn(move || {
        pump_local_owner_stream(
            server,
            &tx,
            out_rx,
            || clock.get().copied(),
            #[cfg(feature = "test-support")]
            |_, _, _, _| {},
        );
    });
    send(
        &mut client,
        &encode_frame_bytes(&request("pending")).unwrap(),
    );
    client.flush().unwrap();
    assert_eq!(rx.len(), 64);
    end.set(Instant::now() + Duration::from_millis(500))
        .unwrap();
    let message = ServerFrame::Goodbye {
        reason: DisconnectReason::HostShutdown,
    };
    let expected = encode_frame_bytes(&message).unwrap();
    out.try_send(message).unwrap();
    let mut reply = vec![0; expected.len()];
    read_exact_with_timeout(&mut client, &mut reply, WAIT, &AtomicBool::new(false)).unwrap();
    assert_eq!(reply, expected);
    run.join().unwrap();
    assert!(rx.is_closed());
    assert_eq!(rx.len(), 64);
}
