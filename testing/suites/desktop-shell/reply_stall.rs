//! DCN-005。在真实暂存成功后填满响应方向，让实际回写函数分别遇到断连和停机。
use super::{
    DEFAULT_INGRESS_IO_TIMEOUT as WAIT, blob_ingress_endpoint_for_data_dir, current_unix_ms,
    handle_blob_ingress_connection, write_ingress_response,
};
use crate::{
    HeadlessHost, HeadlessHostConfig, control_store::TempTestDir, internal::host_paths::HostPaths,
};
use auriga_platform::ipc::{LocalOwnerListener, LocalOwnerStream};
use auriga_transcript_store::blob_file_path;
use std::{
    fs,
    io::ErrorKind,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

fn fill_response_pipe(stream: &mut LocalOwnerStream) -> usize {
    let bytes = vec![0x5a; 32 * 1024];
    let mut total = 0;
    let start = Instant::now();
    for len in [bytes.len(), 512, 4, 1] {
        loop {
            assert!(start.elapsed() < WAIT && total < 16 * 1024 * 1024);
            let n = stream.write_chunk(&bytes[..len], Duration::ZERO).unwrap();
            if n == 0 {
                break;
            }
            total += n;
        }
    }
    assert!(total > 0);
    total
}

fn committed_reply(host: &HeadlessHost, id: &str, cancel: bool) {
    let endpoint = blob_ingress_endpoint_for_data_dir(&host.paths().data_dir.join(id)).unwrap();
    let mut listener =
        LocalOwnerListener::bind(endpoint.clone(), Arc::clone(host.process_registry())).unwrap();
    let client = thread::spawn(move || LocalOwnerStream::connect(&endpoint).unwrap());
    let (server, peer) = listener.accept().unwrap();
    let client = client.join().unwrap();
    let path = blob_file_path(&host.paths().blobs_dir, id).unwrap();
    let handle = tokio::runtime::Handle::current();
    let flag = AtomicBool::new(false);
    let (full_tx, full_rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    let start = Instant::now();
    let before = current_unix_ms();
    let expiry = thread::scope(|scope| {
        let mut client = Some(client);
        let mut frame = auriga_protocol::encode_frame_bytes(&serde_json::json!({
            "blobId": id, "mediaType": "application/octet-stream", "byteLen": 4,
            "ownerClientId": "ignored-test-owner"
        }))
        .unwrap();
        frame.extend_from_slice(b"done");
        client
            .as_mut()
            .unwrap()
            .write_client_until(&frame, start + WAIT, &flag)
            .unwrap();
        scope.spawn(|| {
            let mut failure = None;
            handle_blob_ingress_connection(
                server,
                peer,
                host.app(),
                &flag,
                &handle,
                |stream, stop, response| {
                    assert!(response.ok);
                    let blob = response.blob.as_ref().unwrap();
                    assert_eq!(blob.owner_client_id, "local:owner");
                    assert_eq!(blob.blob_id, id);
                    assert!(blob.is_ephemeral);
                    let expires = blob.expires_at_ms.unwrap();
                    assert!((before..=current_unix_ms()).contains(&(expires - 600_000)));
                    let committed = start.elapsed();
                    let filled = fill_response_pipe(stream);
                    full_tx
                        .send((expires, committed, filled, start.elapsed()))
                        .unwrap();
                    failure = write_ingress_response(stream, stop, response)
                        .err()
                        .map(|e| e.kind());
                },
            );
            done_tx.send((failure, start.elapsed())).unwrap();
        });

        let (expires, committed, filled, full_at) = full_rx.recv_timeout(WAIT).unwrap();
        assert!(matches!(
            done_rx.recv_timeout(Duration::from_millis(75)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ));
        let interrupted = start.elapsed();
        if cancel {
            flag.store(true, Ordering::Release);
        } else {
            drop(client.take());
        }
        let (failure, returned) = done_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        drop(client);
        let closed = start.elapsed();
        assert!(committed <= full_at && full_at < interrupted && interrupted <= returned);
        assert!(closed - full_at < WAIT);
        if cancel {
            assert_eq!(failure, Some(ErrorKind::Interrupted));
        } else {
            assert!(matches!(
                failure,
                Some(
                    ErrorKind::BrokenPipe
                        | ErrorKind::ConnectionReset
                        | ErrorKind::NotConnected
                        | ErrorKind::ConnectionAborted
                )
            ));
        }
        eprintln!(
            "DCN-005 cancel={cancel} filled={filled} committed_us={} full_us={} interrupted_us={} handler_exit_us={} both_closed_us={}",
            committed.as_micros(),
            full_at.as_micros(),
            interrupted.as_micros(),
            returned.as_micros(),
            closed.as_micros()
        );
        expires
    });
    let store = host.transcript_store().unwrap();
    assert_eq!(store.purge_expired_ephemeral_blobs(expiry - 1).unwrap(), 0);
    assert!(fs::read(&path).unwrap() == b"done");
    assert_eq!(store.purge_expired_ephemeral_blobs(expiry).unwrap(), 1);
    assert!(!path.try_exists().unwrap());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dcn_005_commit_precedes_stalled_reply_and_interruption() {
    let root = TempTestDir::new("dcn005-reply");
    let paths = HostPaths::from_data_dir(root.0.join("data"), root.0.join("logs")).unwrap();
    let mut cfg = HeadlessHostConfig::for_paths(paths).unwrap();
    cfg.keyvault_prefer_hardware = false;
    cfg.trusted_desktop_executables = Some(vec![std::env::current_exe().unwrap()]);
    let host = HeadlessHost::start(cfg).unwrap();
    committed_reply(&host, "dcn005-reply-0001", false);
    committed_reply(&host, "dcn005-reply-0002", true);
    host.shutdown().await;
}
