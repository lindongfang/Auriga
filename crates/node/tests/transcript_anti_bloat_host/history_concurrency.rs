//! 在已取到正文、尚未取得第二个只读快照时完成一次真实提交。
use super::*;
use auriga_node::test_support::snapshot::HistoryError;
use auriga_protocol::HistoryDetailResult;

const SID: &str = "r";

struct Fixture {
    reader: HostSnapshotReadAdapter,
    store: Arc<TranscriptStore>,
    request: HistoryDetailParams,
    target: Entry,
    owner: Arc<()>,
    _tmp: TempTestDir,
}

impl Fixture {
    fn new(kind: Kind) -> Self {
        let tmp = TempTestDir::new_private("detail");
        let store = Arc::new(
            TranscriptStore::open(
                tmp.sub("t.db"),
                tmp.sub("blobs"),
                TranscriptStoreConfig::default(),
            )
            .expect("store"),
        );
        let reader = HostSnapshotReadAdapter::new(store.clone());
        let owner = Arc::new(());
        let g = TimelineGeneration::new(40, 41);
        // 裁剪窗口有独占段，折叠时应回收它；原文的前两段仍须保留。
        let mut text = format!("{}{}z", "a".repeat(CHUNK), "b".repeat(CHUNK));
        if kind == Kind::Unknown {
            text.push_str(&"c".repeat(3 * CHUNK));
        }
        let target = entry(SID, g, 1, kind, &text);
        append(&store, target.clone());
        store.flush_session_clean(SID).expect("commit");
        let mut request = position(&store, g);
        let first = reader
            .detail(Arc::downgrade(&owner), &request)
            .expect("first");
        assert!(
            STANDARD
                .decode(first.data_base64)
                .unwrap()
                .eq(&text.as_bytes()[..CHUNK])
        );
        request.offset = first.next_offset.expect("continuation");
        assert_eq!(request.offset, CHUNK as u64);
        Self {
            reader,
            store,
            request,
            target,
            owner,
            _tmp: tmp,
        }
    }

    fn read(&self) -> Result<HistoryDetailResult, HistoryError> {
        self.reader
            .detail(Arc::downgrade(&self.owner), &self.request)
    }

    fn deliver(&self, candidate: HistoryDetailResult) -> Result<(), HistoryError> {
        self.reader.validate_delivery(
            Arc::downgrade(&self.owner),
            &CommandPayload::HistoryDetail(self.request.clone()),
            &mut CommandResponse::HistoryDetail(candidate),
        )
    }

    fn interleave(&self, action: impl FnOnce(&TranscriptStore, Entry) + Send + 'static) {
        let store = self.store.clone();
        let target = self.target.clone();
        self.reader
            .before_next_detail_check(move || action(&store, target));
    }
}

fn position(store: &Arc<TranscriptStore>, g: TimelineGeneration) -> HistoryDetailParams {
    let p = page(store, SID, g, None);
    let row = &p.items[0];
    let meta = &row.details.as_ref().unwrap()[0];
    HistoryDetailParams {
        session_id: SID.into(),
        generation: g,
        subagent_session_id: None,
        item_key: row.item_key.clone(),
        field: meta.field,
        revision: meta.revision.clone(),
        offset: 0,
    }
}

fn unrelated(store: &TranscriptStore, target: &Entry) {
    let g = target.stamp.generation();
    let before = store.history_view(SID).unwrap().unwrap();
    assert_eq!(
        (before.boundary, before.generation, before.gap),
        (1, g, false)
    );
    append(store, entry(SID, g, 2, Kind::AssistantMessage, "x"));
    store
        .flush_session_clean(SID)
        .expect("commit before recheck");
    let after = store.history_view(SID).unwrap().unwrap();
    assert_eq!((after.boundary, after.generation, after.gap), (2, g, false));
}

fn cross_commit(delivery: bool, measure: bool) {
    let f = Fixture::new(Kind::AssistantMessage);
    let expected = f.read().unwrap();
    assert_eq!(expected.status, HistoryStatus::Complete);
    assert_eq!(expected.next_offset, Some((2 * CHUNK) as u64));
    assert!(
        STANDARD
            .decode(&expected.data_base64)
            .unwrap()
            .eq(&vec![b'b'; CHUNK])
    );
    if measure {
        performance::begin();
    }
    if !delivery {
        f.interleave(|store, target| unrelated(store, &target));
    }
    let result = f.read().and_then(|data| {
        assert!(data.eq(&expected));
        if delivery {
            f.interleave(|store, target| unrelated(store, &target));
        }
        f.deliver(data)
    });
    let decoded = measure.then(|| performance::finish().1);
    let latest = f.store.history_view(SID).unwrap().unwrap();
    assert_eq!(latest.boundary, 2, "hook was not reached");
    assert!(latest.detail(&f.request).unwrap().0.eq(&vec![b'b'; CHUNK]));
    println!(
        "delivery={delivery} hook=1 boundary=1->2 offset={} decoded={decoded:?}",
        f.request.offset
    );
    result.expect("unchanged detail across independent commit");
    if let Some(n) = decoded {
        assert_eq!(n, HISTORY_DETAIL_DECOMPRESSED_BYTES);
    }
}

#[test]
fn hdc_002_read() {
    cross_commit(false, false);
}

#[test]
fn hdc_002_delivery() {
    cross_commit(true, false);
}

#[test]
#[ignore = "进程级解压计量，独占运行"]
fn hdc_002_budget() {
    cross_commit(false, true);
    cross_commit(true, true);
}

#[test]
fn hdc_003_changed_revision_with_identical_middle_segment() {
    for delivery in [false, true] {
        for mode in [DeltaMergeMode::Append, DeltaMergeMode::Replace] {
            let f = Fixture::new(Kind::AssistantMessage);
            let expected = f.read().unwrap();
            f.interleave(move |store, mut target| {
                update(&mut target, 2, mode);
                if mode == DeltaMergeMode::Append {
                    target.delta.text_delta = Some("x".into());
                }
                append(store, target);
                store.flush_session_clean(SID).unwrap();
            });
            if delivery {
                assert!(matches!(
                    f.deliver(expected.clone()),
                    Err(HistoryError::Restart)
                ));
            } else {
                assert!(matches!(f.read(), Err(HistoryError::Restart)));
            }
            assert!(matches!(f.read(), Err(HistoryError::Restart)));
            let mut current = position(&f.store, f.request.generation);
            assert_ne!(current.revision, f.request.revision);
            let read =
                |p: &HistoryDetailParams| f.reader.detail(Arc::downgrade(&f.owner), p).unwrap();
            let first = read(&current);
            assert!(
                STANDARD
                    .decode(first.data_base64)
                    .unwrap()
                    .eq(&vec![b'a'; CHUNK])
            );
            current.offset = first.next_offset.unwrap();
            assert_eq!(current.offset, f.request.offset);
            assert!(read(&current).eq(&expected));
        }
    }
}

#[test]
fn hdc_003_same_watermark_compaction_and_missing_piece() {
    let f = Fixture::new(Kind::Unknown);
    f.interleave(|store, _| {
        let report = store.compact_cold_history(cold(SID)).unwrap();
        assert_eq!(report.compacted_items, 1);
        assert!(report.freed_blob_files > 0);
        assert_eq!(store.history_view(SID).unwrap().unwrap().boundary, 1);
    });
    assert!(matches!(f.read(), Err(HistoryError::Restart)));

    let mut next = position(&f.store, f.request.generation);
    assert_ne!(next.revision, f.request.revision);
    next.offset = f.request.offset;
    let part = f.reader.detail(Arc::downgrade(&f.owner), &next).unwrap();
    assert_eq!(part.status, HistoryStatus::Complete);
    assert!(
        STANDARD
            .decode(part.data_base64)
            .unwrap()
            .eq(&vec![b'b'; CHUNK])
    );

    let f = Fixture::new(Kind::AssistantMessage);
    let candidate = f.read().unwrap();
    f.interleave(|store, _| {
        let id = format!(
            "tz-seg-{}",
            &format!("{:x}", Sha256::digest(vec![b'b'; CHUNK]))[..32]
        );
        std::fs::remove_file(blob_file_path(store.blobs_dir(), &id).unwrap()).unwrap();
    });
    assert!(matches!(f.deliver(candidate), Err(HistoryError::Restart)));
    assert!(matches!(f.read(), Err(HistoryError::Restart)));
}

#[test]
fn hdc_003_request_and_delivery_mismatches() {
    let f = Fixture::new(Kind::AssistantMessage);
    let p = &f.request;
    for wrong in [
        HistoryDetailParams {
            session_id: "other".into(),
            ..p.clone()
        },
        HistoryDetailParams {
            generation: TimelineGeneration::new(40, 42),
            ..p.clone()
        },
        HistoryDetailParams {
            subagent_session_id: Some("child".into()),
            ..p.clone()
        },
        HistoryDetailParams {
            item_key: "wrong".into(),
            ..p.clone()
        },
        HistoryDetailParams {
            revision: "2-1-0".into(),
            ..p.clone()
        },
        HistoryDetailParams {
            field: HistoryField::Reasoning,
            ..p.clone()
        },
        HistoryDetailParams {
            offset: (2 * CHUNK + 1) as u64,
            ..p.clone()
        },
    ] {
        assert!(matches!(
            f.reader.detail(Arc::downgrade(&f.owner), &wrong),
            Err(HistoryError::Restart)
        ));
    }
    let original = f.read().unwrap();
    for forged in [
        HistoryDetailResult {
            data_base64: STANDARD.encode(b"x"),
            ..original.clone()
        },
        HistoryDetailResult {
            next_offset: None,
            ..original.clone()
        },
        HistoryDetailResult {
            status: HistoryStatus::WriteGap,
            ..original
        },
    ] {
        assert!(matches!(f.deliver(forged), Err(HistoryError::Restart)));
    }
}

#[test]
fn hdc_004_deleted_changed_generation_and_dropped_owner() {
    let f = Fixture::new(Kind::AssistantMessage);
    f.interleave(|store, _| store.delete_session_hard(SID).unwrap());
    assert!(matches!(f.read(), Err(HistoryError::Restart)));

    let f = Fixture::new(Kind::AssistantMessage);
    let candidate = f.read().unwrap();
    f.interleave(|store, _| {
        store
            .revert_session_turns(SID, TimelineGeneration::new(40, 42), 1)
            .unwrap();
    });
    assert!(matches!(f.deliver(candidate), Err(HistoryError::Restart)));

    let f = Fixture::new(Kind::AssistantMessage);
    let weak = Arc::downgrade(&f.owner);
    f.reader.before_next_detail_check(move || drop(f.owner));
    assert!(matches!(
        f.reader.detail(weak, &f.request),
        Err(HistoryError::Denied)
    ));
}

#[test]
fn hdc_004_rollback_gap_and_released_view() {
    use auriga_transcript_store::store::FailureStage;
    let f = Fixture::new(Kind::AssistantMessage);
    let view = || f.store.history_view(SID).unwrap().unwrap();
    let first = view();
    unrelated(&f.store, &f.target);
    let second = view();
    assert!(
        second
            .pending_detail(&f.request)
            .unwrap()
            .confirm(&first)
            .is_err()
    );
    first.release();
    assert!(first.detail(&f.request).is_err());
    f.interleave(|store, target| {
        store.note_unknown_gap(
            SID,
            target.stamp.generation().encode_token(),
            FailureStage::AdapterRejected,
        );
    });
    assert!(matches!(f.read(), Err(HistoryError::Restart)));
    assert_eq!(f.read().unwrap().status, HistoryStatus::WriteGap);
    f.interleave(|store, target| {
        append(
            store,
            entry(
                SID,
                target.stamp.generation(),
                3,
                Kind::AssistantMessage,
                "y",
            ),
        );
        store.flush_session_clean(SID).unwrap();
        let latest = store.history_view(SID).unwrap().unwrap();
        assert_eq!((latest.boundary, latest.gap), (3, true));
    });
    assert!(matches!(f.read(), Err(HistoryError::Restart)));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn hdc_006_invalid_position_and_minimum_item_limit() -> Check {
    use auriga_protocol::{HISTORY_LIMIT, HISTORY_POSITION_INVALID, MAX_CONTROL_FRAME_BYTES};
    let tmp = TempTestDir::new_private("detail-errors");
    let (host, probe, mut owner, sid) = setup(&tmp).await;
    let store = host.transcript_store().expect("store");
    let g = TimelineGeneration::new(40, 41);
    let mut item = entry(&sid, g, 1, Kind::AssistantMessage, "x");
    item.delta.item_key = "k".repeat(MAX_CONTROL_FRAME_BYTES);
    append(store, item);
    store.flush_session_clean(&sid)?;
    let bad = HistoryDetailParams {
        session_id: sid.clone(),
        generation: g,
        subagent_session_id: None,
        item_key: "key".into(),
        field: HistoryField::Message,
        revision: String::new(),
        offset: 0,
    };
    for (cmd, expected) in [
        (CommandPayload::HistoryDetail(bad), HISTORY_POSITION_INVALID),
        (
            CommandPayload::SessionHistoryPage(request(&sid, g, None)),
            HISTORY_LIMIT,
        ),
    ] {
        assert!(matches!(owner.send_command(cmd).await,
            Err((ContractErrorCategory::InvalidRequest, reason)) if reason == expected));
    }
    assert_eq!(probe.prompts(), 0);
    host.shutdown().await;
    Ok(())
}
