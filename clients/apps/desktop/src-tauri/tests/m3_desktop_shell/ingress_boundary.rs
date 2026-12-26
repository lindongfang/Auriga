//! DCN-005。复用 M3 的隔离宿主，原始通道只负责覆盖 Client 无法声明的边界。
use super::{HeadlessHost, HeadlessHostConfig, TempTestDir, blob_file_path, build_test_paths};
use auriga_client::blob_ingress::{
    blob_ingress_endpoint_for_data_dir, upload_ephemeral_blob_via_ingress,
};
use auriga_platform::ipc::{LocalOwnerEndpoint, LocalOwnerStream, read_exact_with_timeout};
use auriga_protocol::sideband::{
    BlobIngressResponse, DEFAULT_INGRESS_IO_TIMEOUT as WAIT,
    DEFAULT_MAX_EPHEMERAL_BLOB_BYTES as LIMIT, MAX_INGRESS_METADATA_BYTES,
};
use rusqlite::{Connection, OpenFlags};
use std::{
    fs,
    sync::atomic::AtomicBool,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

fn start(tmp: &TempTestDir) -> HeadlessHost {
    let (paths, _) = build_test_paths(tmp);
    let mut cfg = HeadlessHostConfig::for_paths(paths).unwrap();
    cfg.keyvault_prefer_hardware = false;
    cfg.trusted_desktop_executables = Some(vec![std::env::current_exe().unwrap()]);
    HeadlessHost::start(cfg).expect("isolated M3 host")
}

fn now_ms() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap()
}

fn header(id: &str, bytes: usize) -> Vec<u8> {
    let mut json = serde_json::to_vec(&serde_json::json!({
        "blobId": id, "mediaType": "application/octet-stream", "byteLen": bytes,
        "ownerClientId": "ignored-test-owner"
    }))
    .unwrap();
    assert!(json.len() < 4096);
    json.resize(4096, b' ');
    let mut frame = 4096_u32.to_be_bytes().to_vec();
    frame.extend_from_slice(&json);
    frame
}

fn request(host: &HeadlessHost, head: &[u8], body: &[u8]) -> BlobIngressResponse {
    let mut client = LocalOwnerStream::connect(host.blob_ingress_endpoint()).unwrap();
    let stop = AtomicBool::new(false);
    let end = Instant::now() + WAIT;
    client.write_client_until(head, end, &stop).unwrap();
    if !body.is_empty() {
        client.write_client_until(body, end, &stop).unwrap();
    }
    let mut len = [0; 4];
    read_exact_with_timeout(&mut client, &mut len, WAIT, &stop).unwrap();
    let len = usize::try_from(u32::from_be_bytes(len)).unwrap();
    assert!((1..=65536).contains(&len));
    let mut bytes = vec![0; len];
    read_exact_with_timeout(&mut client, &mut bytes, WAIT, &stop).unwrap();
    assert_eq!(
        client.read_with_timeout(&mut [0; 1], WAIT).unwrap(),
        Some(0)
    );
    serde_json::from_slice(&bytes).expect("complete response")
}

fn check_storage(host: &HeadlessHost, id: &str, expected: Option<(&[u8], i64)>) {
    let db = Connection::open_with_flags(
        &host.paths().transcript_db,
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let (objects, refs): (i64, i64) = db
        .query_row(
            "SELECT (SELECT count(*) FROM blobs WHERE blob_id=?1),
                (SELECT count(*) FROM session_blob_refs WHERE blob_id=?1)",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!((objects, refs), (i64::from(expected.is_some()), 0));
    let path = blob_file_path(&host.paths().blobs_dir, id).unwrap();
    if let Some((bytes, expiry)) = expected {
        let valid: bool = db
            .query_row(
                "SELECT owner_client_id='local:owner' AND is_ephemeral=1
             AND root_session_id IS NULL AND expires_at_ms=?2 AND byte_len=?3
             FROM blobs WHERE blob_id=?1",
                rusqlite::params![id, expiry, i64::try_from(bytes.len()).unwrap()],
                |row| row.get(0),
            )
            .unwrap();
        assert!(
            valid && fs::read(path).unwrap() == bytes,
            "lease or bytes differ"
        );
    } else {
        assert!(!path.try_exists().unwrap());
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dcn_005_header_length_size_and_expiry() {
    const ID: &str = "dcn005-limit-0001";
    let tmp = TempTestDir::new("dcn005-header");
    let host = start(&tmp);
    let data = &host.paths().data_dir;
    let hash = LocalOwnerEndpoint::data_dir_hash(data).unwrap();
    let expected = LocalOwnerEndpoint::from_tag(&format!("b-{hash:016x}")).unwrap();
    assert_eq!(host.blob_ingress_endpoint(), &expected);
    assert_eq!(blob_ingress_endpoint_for_data_dir(data).unwrap(), expected);
    assert_eq!(
        (MAX_INGRESS_METADATA_BYTES, LIMIT, WAIT),
        (4096, 16 * 1024 * 1024, Duration::from_secs(5))
    );
    let body_ready = host.watch_local_blob_body_for_test();
    for len in [0_u32, 4097] {
        let started = Instant::now();
        // 不发送后继字节即可收齐错误响应，防止先按声明读取元数据再拒绝。
        let response = request(&host, &len.to_be_bytes(), &[]);
        assert!(!response.ok && response.blob.is_none());
        assert_eq!(response.error.as_deref(), Some("元数据长度越界"));
        assert!(started.elapsed() < WAIT);
        eprintln!(
            "DCN-005 meta={len} rejected_and_closed_us={}",
            started.elapsed().as_micros()
        );
    }
    let response = request(&host, &header(ID, LIMIT + 1), &[]);
    assert!(!response.ok && response.blob.is_none());
    assert_eq!(response.error.as_deref(), Some("临时附件超过 16 MiB 上限"));
    let mut bytes = vec![0x5a; LIMIT + 1];
    let over = upload_ephemeral_blob_via_ingress(
        &expected,
        ID,
        "application/octet-stream",
        &bytes,
        600,
        WAIT,
    );
    assert_eq!(over.unwrap_err(), "临时附件超过 16 MiB 上限");
    check_storage(&host, ID, None);
    assert!(matches!(
        body_ready.try_recv(),
        Err(std::sync::mpsc::TryRecvError::Empty)
    ));

    bytes.truncate(LIMIT);
    let before = now_ms();
    let response = request(&host, &header(ID, LIMIT), &bytes);
    let after = now_ms();
    body_ready.recv_timeout(WAIT).unwrap();
    assert!(response.ok && response.error.is_none());
    let blob = response.blob.expect("staged");
    assert_eq!(blob.blob_id, ID);
    assert_eq!(blob.owner_client_id, "local:owner");
    assert_eq!(blob.byte_len, u64::try_from(LIMIT).unwrap());
    assert!(blob.is_ephemeral && blob.root_session_id.is_none());
    let expiry = blob.expires_at_ms.unwrap();
    assert!((before..=after).contains(&(expiry - 600_000)));
    let store = host.transcript_store().unwrap();
    assert_eq!(store.purge_expired_ephemeral_blobs(expiry - 1).unwrap(), 0);
    check_storage(&host, ID, Some((&bytes, expiry)));
    assert_eq!(store.purge_expired_ephemeral_blobs(expiry).unwrap(), 1);
    check_storage(&host, ID, None);
    eprintln!("DCN-005 meta=4096 bytes={LIMIT} ttl_ms=600000 expiry_minus_one=1 expiry=0");
    let retry = upload_ephemeral_blob_via_ingress(
        &expected,
        ID,
        "application/octet-stream",
        b"retry",
        600,
        WAIT,
    )
    .expect("same identifier reusable after expiry");
    check_storage(&host, ID, Some((b"retry", retry.expires_at_ms.unwrap())));
    host.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dcn_005_partial_body_disconnect_then_shutdown_and_restart() {
    const SHORT: &str = "dcn005-short-0001";
    const STOP: &str = "dcn005-abort-0001";
    let tmp = TempTestDir::new("dcn005-cancel");
    let host = start(&tmp);
    let begin = Instant::now();
    let partial = |id| {
        let body_ready = host.watch_local_blob_body_for_test();
        let mut client = LocalOwnerStream::connect(host.blob_ingress_endpoint()).unwrap();
        let mut frame = header(id, 4);
        frame.extend_from_slice(b"ab");
        client
            .write_client_until(&frame, Instant::now() + WAIT, &AtomicBool::new(false))
            .unwrap();
        body_ready
            .recv_timeout(WAIT)
            .expect("past trust and header checks");
        client
    };
    drop(partial(SHORT));
    let disconnected = begin.elapsed();
    let mut client = partial(STOP);
    let cancelled = begin.elapsed();
    host.shutdown().await;
    let stopped = begin.elapsed();
    assert_eq!(
        client.read_with_timeout(&mut [0; 1], WAIT).unwrap(),
        Some(0)
    );
    drop(client);
    let closed = begin.elapsed();
    eprintln!(
        "DCN-005 disconnect_us={} cancel_us={} host_exit_us={} client_eof_us={}",
        disconnected.as_micros(),
        cancelled.as_micros(),
        stopped.as_micros(),
        closed.as_micros()
    );
    assert!(stopped.checked_sub(disconnected).is_some_and(|d| d < WAIT));
    assert!(closed.checked_sub(cancelled).is_some_and(|d| d < WAIT));
    assert!(LocalOwnerStream::try_connect(host.blob_ingress_endpoint()).is_err());
    check_storage(&host, SHORT, None);
    check_storage(&host, STOP, None);
    drop(host);

    let host = start(&tmp);
    for id in [SHORT, STOP] {
        let blob = upload_ephemeral_blob_via_ingress(
            host.blob_ingress_endpoint(),
            id,
            "application/octet-stream",
            b"done",
            600,
            WAIT,
        )
        .expect("upload after restart");
        check_storage(&host, id, Some((b"done", blob.expires_at_ms.unwrap())));
    }
    host.shutdown().await;
}
