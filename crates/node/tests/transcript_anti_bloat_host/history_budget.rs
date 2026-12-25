//! 复用现有进程级计数器，每个样本独占测试进程。只生成合成输入。
use super::*;
use auriga_protocol::{
    ContractErrorCategory, DisplayFacts, HISTORY_DETAIL_BYTES as CHUNK,
    HISTORY_DETAIL_DECOMPRESSED_BYTES, HISTORY_RESTART_REQUIRED, HistoryDetailParams,
    HistoryFieldRef, TimelineHistoryItem,
};
use auriga_transcript_store::{
    DEFAULT_MAX_ITEM_PERSIST_BYTES, TRUNCATION_MARKER, blob_file_path, performance,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use sha2::{Digest, Sha256};
use std::collections::HashSet;

#[path = "history_concurrency.rs"]
mod concurrency;

fn piece(tag: &str, index: usize) -> String {
    let mut text = format!("{tag}:{index}-");
    text.push_str(&"中🌱".repeat((CHUNK - text.len()) / 7));
    text.push_str(&"z".repeat(CHUNK - text.len()));
    assert_eq!(text.len(), CHUNK);
    text
}

fn report(store: &TranscriptStore, kind: Kind, segments: usize) -> Check {
    let (writes, decoded) = performance::finish();
    let mut sealed = HashSet::new();
    let mut total = 0_u64;
    for (id, size) in writes {
        if id.starts_with("tz-seg-") {
            assert!(sealed.insert(id.clone()), "sealed segment rewritten");
        }
        assert_eq!(
            std::fs::metadata(blob_file_path(store.blobs_dir(), &id)?)?.len(),
            size
        );
        total += size;
    }
    assert_eq!(sealed.len(), segments);
    assert_eq!(total > 0, segments > 0);
    println!(
        "IMB-025 kind={kind:?} object_writes_bytes={total} sealed={} write_decoded={decoded}",
        sealed.len()
    );
    Ok(())
}

fn large(
    store: &TranscriptStore,
    sid: &str,
    g: TimelineGeneration,
    seq: u64,
    kind: Kind,
) -> Result<String, Box<dyn std::error::Error>> {
    const N: usize = 17;
    let mut raw = String::new();
    let mut e = entry(sid, g, seq, kind, "");
    if kind == Kind::ApprovalCard {
        e.delta.approval_card = Some(super::facts::approval(seq, None));
    }
    performance::begin();
    for i in 0..N {
        let part = piece(&format!("{kind:?}"), i);
        raw.push_str(&part);
        if kind == Kind::FileDiff {
            continue;
        }
        if i > 0 {
            update(&mut e, seq + i as u64, DeltaMergeMode::Append);
        }
        e.delta.text_delta = Some(part);
        e.delta.is_complete = i + 1 == N;
        append(store, e.clone());
        store.flush_session_clean(sid)?;
    }
    if kind == Kind::FileDiff {
        let hash = format!("{:x}", Sha256::digest(raw.as_bytes()));
        let id = format!("df-{}", &hash[..32]);
        store.put_session_readonly_blob(&id, sid, "text/plain", raw.as_bytes())?;
        e.delta.file_diff = Some(diff(&raw[..4], raw.len() as u64, Some(id)));
        append(store, e);
        store.flush_session_clean(sid)?;
    }
    report(store, kind, N)?;
    assert!(raw.len() > auriga_protocol::HISTORY_PAGE_DECOMPRESSED_BYTES);
    Ok(raw)
}

fn retain(raw: &str) -> (String, usize, usize) {
    let available = DEFAULT_MAX_ITEM_PERSIST_BYTES - TRUNCATION_MARKER.len();
    let head = available * 40 / 100;
    let start = raw.floor_char_boundary(head);
    let end = raw.ceil_char_boundary(raw.len() - (available - head));
    (
        format!("{}{TRUNCATION_MARKER}{}", &raw[..start], &raw[end..]),
        start,
        end,
    )
}

async fn measure_page(
    owner: &mut InProcessProtocolClient,
    sid: &str,
    g: TimelineGeneration,
    scope: Option<&str>,
) -> SessionHistoryPageResult {
    performance::begin();
    let row = owner.read_summary(sid).await;
    assert_eq!(row.session_id, sid);
    let (writes, decoded) = performance::finish();
    assert!(writes.is_empty());
    assert_eq!(decoded, 0);
    performance::begin();
    let CommandResponse::SessionHistoryPage(p) = owner
        .send_command(CommandPayload::SessionHistoryPage(request(sid, g, scope)))
        .await
        .expect("page")
    else {
        panic!("history page")
    };
    let (writes, page_bytes) = performance::finish();
    assert!(writes.is_empty());
    assert_eq!(page_bytes, 0);
    assert_eq!(p.subagent_session_id.as_deref(), scope);
    assert_eq!(p.session_id, sid);
    assert!(p.next_continuation.is_none() && !p.has_write_gap);
    assert_eq!(p.generation, Some(g));
    println!(
        "IMB-025 list_decoded={decoded} page_decoded={page_bytes} items={}",
        p.items.len()
    );
    p
}

fn check_original(meta: &HistoryFieldRef, raw: &str) {
    assert_eq!(meta.status, HistoryStatus::Available);
    assert_eq!(meta.raw_bytes, Some(raw.len() as u64));
    assert_eq!(
        (
            meta.discarded_bytes,
            meta.discarded_from,
            meta.discarded_through
        ),
        (None, None, None)
    );
}

async fn details(
    owner: &mut InProcessProtocolClient,
    p: &SessionHistoryPageResult,
    row: &TimelineHistoryItem,
    field: &HistoryFieldRef,
    expected: &str,
    status: HistoryStatus,
) -> HistoryDetailParams {
    let mut offset = 0;
    let mut q = HistoryDetailParams {
        session_id: p.session_id.clone(),
        generation: p.generation.expect("generation"),
        subagent_session_id: row.subagent_session_id.clone(),
        item_key: row.item_key.clone(),
        field: field.field,
        revision: field.revision.clone(),
        offset: 0,
    };
    let mut peak = 0;
    while offset < expected.len() {
        q.offset = offset as u64;
        performance::begin();
        let response = owner
            .send_command(CommandPayload::HistoryDetail(q.clone()))
            .await;
        let (writes, decoded) = performance::finish();
        assert!(writes.is_empty());
        peak = peak.max(decoded);
        assert!(
            decoded <= HISTORY_DETAIL_DECOMPRESSED_BYTES,
            "{:?} {:?} offset={offset} decoded={decoded} detail_received={}",
            row.kind,
            field.field,
            matches!(response, Ok(CommandResponse::HistoryDetail(_)))
        );
        let Ok(CommandResponse::HistoryDetail(data)) = response else {
            panic!(
                "missing detail {:?} {:?} offset={offset} decoded={decoded}",
                row.kind, field.field
            )
        };
        assert_eq!(data.status, status);
        let bytes = STANDARD.decode(data.data_base64).expect("base64");
        assert!((1..=CHUNK).contains(&bytes.len()));
        let end = offset + bytes.len();
        assert!(
            expected.as_bytes().get(offset..end) == Some(bytes.as_slice()),
            "mismatch at {offset}"
        );
        assert_eq!(
            data.next_offset,
            (end < expected.len()).then_some(end as u64)
        );
        offset = end;
    }
    assert_eq!(offset, expected.len());
    println!(
        "IMB-025 kind={:?} field={:?} returned={offset} detail_decoded_peak={peak}",
        row.kind, field.field
    );
    q
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
#[ignore = "进程级计量，按完整用例名独占执行"]
async fn imb_025_per_field_writes_list_page_and_detail() -> Check {
    let tmp = TempTestDir::new_private("imb025");
    let (host, probe, mut owner, sid) = setup(&tmp).await;
    let store = host.transcript_store().expect("store");
    let g = TimelineGeneration::new(25, 1);
    let mut expected = vec![];
    for (seq, kind, field) in [
        (1, Kind::UserPrompt, HistoryField::Message),
        (21, Kind::AssistantMessage, HistoryField::Message),
        (41, Kind::ReasoningBlock, HistoryField::Reasoning),
        (61, Kind::ApprovalCard, HistoryField::Message),
        (81, Kind::FileDiff, HistoryField::DiffText),
    ] {
        expected.push((kind, field, large(store, &sid, g, seq, kind)?));
    }
    let mut tool = entry(&sid, g, 101, Kind::ToolCall, "result");
    let input = "输入🌱".repeat(33_000);
    let output = "输出🍀".repeat(41_000);
    performance::begin();
    tool.delta.display = Some(Box::new(DisplayFacts {
        input: Some(input.clone()),
        ..Default::default()
    }));
    append(store, tool.clone());
    store.flush_session_clean(&sid)?;
    update(&mut tool, 102, DeltaMergeMode::Append);
    tool.delta.display = Some(Box::new(DisplayFacts {
        output: Some(output.clone()),
        ..Default::default()
    }));
    append(store, tool);
    store.flush_session_clean(&sid)?;
    // 两次相同正文与重复的 UTF-8 分段均按内容去重；已封段不得重写。
    let mut unique = HashSet::new();
    for mut text in ["result", input.as_str(), output.as_str()] {
        while !text.is_empty() {
            let (part, rest) = text.split_at(text.floor_char_boundary(CHUNK.min(text.len())));
            unique.insert(part);
            text = rest;
        }
    }
    report(store, Kind::ToolCall, unique.len())?;
    let p = measure_page(&mut owner, &sid, g, None).await;
    assert_eq!(p.items.len(), expected.len() + 1);
    for (row, (kind, field, raw)) in p.items.iter().zip(expected) {
        assert!(row.kind == kind && row.text.len() <= 1024 && row.is_complete);
        let [meta] = row.details.as_deref().expect("field") else {
            panic!("single field")
        };
        assert_eq!((meta.field, meta.status), (field, HistoryStatus::Available));
        assert_eq!(meta.raw_bytes, Some(raw.len() as u64));
        assert_eq!(meta.discarded_bytes, None);
        details(&mut owner, &p, row, meta, &raw, HistoryStatus::Complete).await;
    }
    let row = p.items.last().expect("tool");
    assert_eq!(row.kind, Kind::ToolCall);
    let fields = row.details.as_deref().expect("tool details");
    assert_eq!(fields.len(), 2);
    let sources = [
        (HistoryField::ToolInput, input.as_str()),
        (HistoryField::ToolOutput, output.as_str()),
    ];
    for (field, raw) in sources {
        let meta = fields.iter().find(|v| v.field == field).expect("field");
        check_original(meta, raw);
        details(&mut owner, &p, row, meta, raw, HistoryStatus::Complete).await;
    }
    assert_eq!(probe.prompts(), 0);
    drop(owner);
    host.shutdown().await;
    drop(host);
    check_legacy_tool(&tmp, &sid, g, sources).await?;
    small_limit_adapter()
}

async fn check_legacy_tool(
    tmp: &TempTestDir,
    sid: &str,
    g: TimelineGeneration,
    sources: [(HistoryField, &str); 2],
) -> Check {
    let mut legacy = DisplayFacts::default();
    for (field, raw) in sources {
        let (retained, start, end) = retain(raw);
        let loss = Some(HistoryFieldRef {
            field,
            revision: if field == HistoryField::ToolInput {
                "101"
            } else {
                "102"
            }
            .into(),
            status: HistoryStatus::Truncated,
            raw_bytes: Some(raw.len() as u64),
            discarded_bytes: Some((end - start) as u64),
            discarded_from: Some(start as u64),
            discarded_through: Some((end - 1) as u64),
        });
        if field == HistoryField::ToolInput {
            legacy.input = Some(retained);
            legacy.input_loss = loss;
        } else {
            legacy.output = Some(retained);
            legacy.output_loss = loss;
        }
    }
    install_legacy_window(tmp, sid, 101, Some(&legacy))?;
    let (host, probe) = super::super::start_host(tmp);
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let p = measure_page(&mut owner, sid, g, None).await;
    let row = p.items.last().expect("legacy tool");
    let fields = row.details.as_deref().expect("tool details");
    assert_eq!(fields.len(), 2);
    for (field, raw) in sources {
        let meta = fields.iter().find(|v| v.field == field).expect("field");
        let (retained, start, end) = retain(raw);
        assert_eq!(meta.status, HistoryStatus::Truncated);
        assert_eq!(meta.raw_bytes, Some(raw.len() as u64));
        assert_eq!(meta.discarded_bytes, Some((end - start) as u64));
        assert_eq!(meta.discarded_from, Some(start as u64));
        assert_eq!(meta.discarded_through, Some((end - 1) as u64));
        details(
            &mut owner,
            &p,
            row,
            meta,
            &retained,
            HistoryStatus::Truncated,
        )
        .await;
    }
    assert_eq!(probe.prompts(), 0);
    host.shutdown().await;
    Ok(())
}

// 自设还原限额仅在独立展示库和宿主适配器上核对。上面的同版 Node 仍用默认配置。
fn small_limit_adapter() -> Check {
    let tmp = TempTestDir::new_private("hseg006");
    let open_store =
        |cfg| TranscriptStore::open(tmp.path.join("transcript.db"), tmp.path.join("blobs"), cfg);
    let g = TimelineGeneration::new(41, 6);
    let inputs = [
        (Kind::ToolCall, "p".repeat(96 * 1024)),
        (Kind::AssistantMessage, "c".repeat(96 * 1024)),
    ];
    let store = open_store(TranscriptStoreConfig::default())?;
    for (i, (kind, text)) in inputs.iter().enumerate() {
        append(&store, entry("r", g, i as u64 + 1, *kind, text));
    }
    store.flush_session_clean("r")?;
    store.shutdown()?;
    drop(store);
    let store = Arc::new(open_store(TranscriptStoreConfig {
        max_item_persist_bytes: 4096,
        max_decompress_bytes: 4096,
        ..Default::default()
    })?);
    let reader = HostSnapshotReadAdapter::new(store.clone());
    let owner = Arc::new(());
    performance::begin();
    let p = reader
        .bound_page(Arc::downgrade(&owner), &request("r", g, None))
        .expect("page");
    let (writes, decoded) = performance::finish();
    assert!(writes.is_empty() && decoded == 0 && !p.has_write_gap);
    assert_eq!(p.items.len(), inputs.len());
    for (item, (kind, text)) in p.items.iter().zip(inputs) {
        assert!(item.kind == kind && item.text.len() <= 1024);
        let [field] = item.details.as_deref().expect("details") else {
            panic!("single field")
        };
        assert_eq!(
            (field.field, field.status, field.raw_bytes),
            (
                HistoryField::Message,
                HistoryStatus::Available,
                Some(text.len() as u64)
            )
        );
        let mut q = HistoryDetailParams {
            session_id: "r".into(),
            generation: g,
            subagent_session_id: None,
            item_key: item.item_key.clone(),
            field: field.field,
            revision: field.revision.clone(),
            offset: 0,
        };
        let mut peak = 0;
        let mut offset = 0;
        while offset < text.len() {
            q.offset = offset as u64;
            performance::begin();
            let result = reader.detail(Arc::downgrade(&owner), &q).expect("detail");
            let (writes, bytes) = performance::finish();
            assert!(writes.is_empty() && bytes <= CHUNK);
            peak = peak.max(bytes);
            let part = STANDARD.decode(result.data_base64)?;
            assert_eq!(result.status, HistoryStatus::Complete);
            assert!((1..=CHUNK).contains(&part.len()));
            let end = offset + part.len();
            assert!(part.eq(&text.as_bytes()[offset..end]));
            assert_eq!(result.next_offset, (end < text.len()).then_some(end as u64));
            offset = end;
        }
        println!(
            "HSEG-006 adapter limit=4096 kind={kind:?} page_decoded={decoded} detail_peak={peak} returned={offset}"
        );
    }
    store.shutdown()?;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
#[ignore = "进程级计量，按完整用例名独占执行"]
async fn imb_025_unknown_before_reopen() -> Check {
    let tmp = TempTestDir::new_private("imb025-u");
    let (host, probe, mut owner, sid) = setup(&tmp).await;
    let store = host.transcript_store().expect("store");
    let g = TimelineGeneration::new(25, 2);
    let mut e = entry(&sid, g, 1, Kind::Unknown, "");
    let mut raw = String::new();
    for seq in 1..=2 {
        if seq > 1 {
            update(&mut e, seq, DeltaMergeMode::Append);
        }
        let part = format!("part-{seq}{}尾-{seq}", "界🌱".repeat(50_000));
        raw.push_str(&part);
        e.delta.text_delta = Some(part);
        e.delta.is_complete = seq == 2;
        performance::begin();
        append(store, e.clone());
        store.flush_session_clean(&sid)?;
        let (writes, decoded) = performance::finish();
        let bytes: u64 = writes.iter().map(|(_, n)| n).sum();
        assert!(bytes > 0);
        println!(
            "IMB-025 kind=Unknown batch={seq} object_writes_bytes={bytes} write_decoded={decoded}"
        );
    }
    let p = measure_page(&mut owner, &sid, g, None).await;
    let [row] = p.items.as_slice() else {
        panic!("single anchor")
    };
    assert_eq!((row.kind, row.stamp.event_seq().get()), (Kind::Unknown, 2));
    let [meta] = row.details.as_deref().expect("reference") else {
        panic!("message")
    };
    assert_eq!(meta.field, HistoryField::Message);
    check_original(meta, &raw);
    let stored = store.query_turns_page(&sid, g, TurnPageDirection::ForwardFromFirst, None, 1)?;
    let retained = &stored.items[0].text;
    let (head, tail) = retained.split_once(TRUNCATION_MARKER).expect("window");
    assert!(
        retained.len() <= DEFAULT_MAX_ITEM_PERSIST_BYTES && !head.is_empty() && !tail.is_empty()
    );
    assert!(raw.starts_with(head) && raw.ends_with(tail));
    assert_eq!(
        stored.items[0].truncated_bytes,
        (raw.len() - head.len() - tail.len()) as u64
    );
    assert_eq!(probe.prompts(), 0);
    assert_eq!(
        (raw.len(), head.len(), tail.len()),
        (700_022, 104_841, 157_260)
    );
    assert_eq!(retained.len(), 262_141);
    assert_eq!(stored.items[0].payload_raw_bytes, 262_141);
    assert_eq!(stored.items[0].truncated_bytes, 437_921);
    let observer = db(store.db_path());
    let version = count(&observer, "PRAGMA data_version");
    details(&mut owner, &p, row, meta, &raw, HistoryStatus::Complete).await;
    assert_eq!(count(&observer, "PRAGMA data_version"), version);
    drop(observer);
    drop(owner);
    host.shutdown().await;
    drop(host);

    let (host, probe) = super::super::start_host(&tmp);
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let p = measure_page(&mut owner, &sid, g, None).await;
    let [row] = p.items.as_slice() else {
        panic!("reopened anchor")
    };
    assert_eq!(row.stamp.event_seq().get(), 2);
    assert_eq!(row.details.as_deref(), Some(std::slice::from_ref(meta)));
    details(&mut owner, &p, row, meta, &raw, HistoryStatus::Complete).await;
    assert_eq!(probe.prompts(), 0);
    drop(owner);
    host.shutdown().await;
    drop(host);

    // 旧库只有已截断的窗口，不能误报完整原文。
    install_legacy_window(&tmp, &sid, 1, None)?;
    let (host, probe) = super::super::start_host(&tmp);
    let mut owner = InProcessProtocolClient::connect_local_owner(&host).await;
    let p = measure_page(&mut owner, &sid, g, None).await;
    let [row] = p.items.as_slice() else {
        panic!("legacy anchor")
    };
    let [meta] = row.details.as_deref().expect("legacy reference") else {
        panic!("legacy message")
    };
    assert_eq!(
        (meta.field, meta.status),
        (HistoryField::Message, HistoryStatus::Truncated)
    );
    assert_eq!(meta.raw_bytes, Some(262_141));
    assert_eq!(meta.discarded_bytes, Some(437_921));
    details(&mut owner, &p, row, meta, retained, HistoryStatus::Complete).await;
    assert_eq!(probe.prompts(), 0);
    host.shutdown().await;
    Ok(())
}

async fn check_message(
    owner: &mut InProcessProtocolClient,
    store: &TranscriptStore,
    event: &Entry,
    raw: &str,
    sliding: bool,
) -> HistoryDetailParams {
    let sid = &event.root_session_id;
    let g = event.stamp.generation();
    let scope = event.delta.subagent_session_id.as_deref();
    let p = measure_page(owner, sid, g, scope).await;
    let row = p
        .items
        .iter()
        .find(|r| r.item_key == event.delta.item_key)
        .expect("message");
    assert_eq!(row.kind, event.delta.kind);
    assert_eq!(row.stamp, event.stamp);
    assert_eq!(row.subagent_session_id.as_deref(), scope);
    let [meta] = row.details.as_deref().expect("reference") else {
        panic!("single field")
    };
    assert_eq!(meta.field, HistoryField::Message);

    // 首次按预算取尾，后续按实际锁定的头长取尾。正文中也含同名字面量。
    let (expected, dropped) = if raw.len() > DEFAULT_MAX_ITEM_PERSIST_BYTES {
        let (mut text, head, mut end) = retain(raw);
        if sliding {
            let available = DEFAULT_MAX_ITEM_PERSIST_BYTES - TRUNCATION_MARKER.len() - head;
            end = raw.ceil_char_boundary(raw.len() - available);
            text = format!("{}{TRUNCATION_MARKER}{}", &raw[..head], &raw[end..]);
        }
        (text, (end - head) as u64)
    } else {
        (raw.to_owned(), 0)
    };
    check_original(meta, raw);
    let snapshot = store
        .query_turns_page_scoped(sid, g, scope, TurnPageDirection::ForwardFromFirst, None, 1)
        .expect("snapshot");
    let anchor = snapshot
        .items
        .iter()
        .find(|i| i.item_key == row.item_key)
        .expect("stored");
    assert!(anchor.text.eq(&expected));
    assert_eq!(anchor.truncated_bytes, dropped);
    assert_eq!(anchor.payload_raw_bytes, expected.len() as u64);
    let observer = db(store.db_path());
    let version = count(&observer, "PRAGMA data_version");
    let pending = details(owner, &p, row, meta, raw, HistoryStatus::Complete).await;
    assert_eq!(count(&observer, "PRAGMA data_version"), version);
    assert!(pending.offset > 0);
    pending
}

async fn expect_restart(owner: &mut InProcessProtocolClient, q: HistoryDetailParams) {
    assert!(matches!(
        owner.send_command(CommandPayload::HistoryDetail(q)).await,
        Err((ContractErrorCategory::InternalUnavailable, reason)) if reason == HISTORY_RESTART_REQUIRED
    ));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
#[ignore = "进程级计量，按完整用例名独占执行"]
async fn hseg_002_003_scoped_message_updates() -> Check {
    let tmp = TempTestDir::new_private("hseg");
    let (host, probe, mut owner, sid) = setup(&tmp).await;
    let store = host.transcript_store().expect("store");
    let g = TimelineGeneration::new(41, 1);
    append(
        store,
        delegation(&sid, g, 1, "child", SubagentStatus::Running),
    );
    let mut raw = format!("首{TRUNCATION_MARKER}{}", "界🌱".repeat(12_000));
    let mut parent = entry(&sid, g, 2, Kind::ToolCall, &raw);
    let child_raw = "子域🌱".repeat(35_000);
    let mut child = entry(&sid, g, 3, Kind::Unknown, &child_raw);
    child.delta.item_key.clone_from(&parent.delta.item_key);
    child.delta.subagent_session_id = Some("child".into());
    append(store, parent.clone());
    append(store, child.clone());
    store.flush_session_clean(&sid)?;
    let mut previous = check_message(&mut owner, store, &parent, &raw, false).await;
    let other = check_message(&mut owner, store, &child, &child_raw, false).await;
    expect_restart(
        &mut owner,
        HistoryDetailParams {
            subagent_session_id: None,
            ..other.clone()
        },
    )
    .await;
    expect_restart(
        &mut owner,
        HistoryDetailParams {
            field: HistoryField::Reasoning,
            ..previous.clone()
        },
    )
    .await;

    for (seq, mode, text) in [
        (
            4,
            DeltaMergeMode::Append,
            format!("{}{TRUNCATION_MARKER}尾", "🌱文".repeat(30_000)),
        ),
        (5, DeltaMergeMode::Append, "小步追加🌱".to_string()),
        (6, DeltaMergeMode::Append, "再追加".repeat(35_000)),
        (7, DeltaMergeMode::Replace, "换新🍀".repeat(30_000)),
    ] {
        let sliding = mode == DeltaMergeMode::Append && raw.len() > DEFAULT_MAX_ITEM_PERSIST_BYTES;
        if mode == DeltaMergeMode::Replace {
            raw.clear();
        }
        raw.push_str(&text);
        update(&mut parent, seq, mode);
        parent.delta.text_delta = Some(text);
        append(store, parent.clone());
        store.flush_session_clean(&sid)?;
        expect_restart(&mut owner, previous).await;
        previous = check_message(&mut owner, store, &parent, &raw, sliding).await;
    }
    update(&mut parent, 8, DeltaMergeMode::Replace);
    parent.delta.text_delta = Some("短".into());
    append(store, parent);
    store.flush_session_clean(&sid)?;
    expect_restart(&mut owner, previous).await;
    let p = measure_page(&mut owner, &sid, g, None).await;
    let short = p
        .items
        .iter()
        .find(|r| r.kind == Kind::ToolCall)
        .expect("short");
    assert!(short.text == "短" && short.details.is_none());
    assert_eq!(
        check_message(&mut owner, store, &child, &child_raw, false).await,
        other
    );

    let next = TimelineGeneration::new(41, 2);
    store.revert_session_turns(&sid, next, 1)?;
    expect_restart(&mut owner, other.clone()).await;
    store.inject_fail_next_write_for_test();
    append(store, entry(&sid, next, 9, Kind::Unknown, "gap"));
    assert!(store.flush_session_clean(&sid).is_err());
    let query = CommandPayload::SessionHistoryPage(request(&sid, next, Some("child")));
    let Ok(CommandResponse::SessionHistoryPage(page)) = owner.send_command(query).await else {
        panic!("gap page")
    };
    assert!(page.has_write_gap);
    let q = HistoryDetailParams {
        generation: next,
        ..other
    };
    assert!(matches!(
        owner.send_command(CommandPayload::HistoryDetail(q)).await,
        Ok(CommandResponse::HistoryDetail(d)) if d.status == HistoryStatus::WriteGap
    ));
    assert_eq!(probe.prompts(), 0);
    host.shutdown().await;
    Ok(())
}
