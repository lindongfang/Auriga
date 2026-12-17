//! 复用现有进程级计数器，每个样本独占测试进程。只生成合成输入。
use super::*;
use auriga_protocol::{
    DisplayFacts, HISTORY_DETAIL_BYTES as CHUNK, HISTORY_DETAIL_DECOMPRESSED_BYTES,
    HISTORY_PAGE_DECOMPRESSED_BYTES, HistoryDetailParams, HistoryFieldRef, TimelineHistoryItem,
};
use auriga_transcript_store::{
    DEFAULT_MAX_ITEM_PERSIST_BYTES, TRUNCATION_MARKER, blob_file_path, performance,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use sha2::{Digest, Sha256};
use std::collections::HashSet;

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
    assert!(raw.len() > HISTORY_PAGE_DECOMPRESSED_BYTES);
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
) -> SessionHistoryPageResult {
    performance::begin();
    let row = owner.read_summary(sid).await;
    assert_eq!(row.session_id, sid);
    let (writes, decoded) = performance::finish();
    assert!(writes.is_empty());
    assert_eq!(decoded, 0);
    performance::begin();
    let CommandResponse::SessionHistoryPage(p) = owner
        .send_command(CommandPayload::SessionHistoryPage(request(sid, g, None)))
        .await
        .expect("page")
    else {
        panic!("history page")
    };
    let (writes, page_bytes) = performance::finish();
    assert!(writes.is_empty() && page_bytes <= HISTORY_PAGE_DECOMPRESSED_BYTES);
    assert!(p.next_continuation.is_none() && !p.has_write_gap);
    assert_eq!(p.generation, Some(g));
    println!(
        "IMB-025 list_decoded={decoded} page_decoded={page_bytes} items={}",
        p.items.len()
    );
    p
}

async fn details(
    owner: &mut InProcessProtocolClient,
    p: &SessionHistoryPageResult,
    row: &TimelineHistoryItem,
    field: &HistoryFieldRef,
    expected: &str,
    status: HistoryStatus,
) {
    let mut offset = 0;
    let mut peak = 0;
    while offset < expected.len() {
        let q = HistoryDetailParams {
            session_id: p.session_id.clone(),
            generation: p.generation.expect("generation"),
            subagent_session_id: None,
            item_key: row.item_key.clone(),
            field: field.field,
            revision: field.revision.clone(),
            offset: offset as u64,
        };
        performance::begin();
        let response = owner.send_command(CommandPayload::HistoryDetail(q)).await;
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
    report(store, Kind::ToolCall, 0)?;
    let p = measure_page(&mut owner, &sid, g).await;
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
    for (field, raw) in [
        (HistoryField::ToolInput, input),
        (HistoryField::ToolOutput, output),
    ] {
        let meta = fields.iter().find(|v| v.field == field).expect("field");
        let (retained, start, end) = retain(&raw);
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
    let p = measure_page(&mut owner, &sid, g).await;
    let [row] = p.items.as_slice() else {
        panic!("single anchor")
    };
    assert_eq!((row.kind, row.stamp.event_seq().get()), (Kind::Unknown, 2));
    let [meta] = row.details.as_deref().expect("reference") else {
        panic!("message")
    };
    assert_eq!(
        (meta.field, meta.status),
        (HistoryField::Message, HistoryStatus::Truncated)
    );
    let stored = store.query_turns_page(&sid, g, TurnPageDirection::ForwardFromFirst, None, 1)?;
    let retained = &stored.items[0].text;
    let (head, tail) = retained.split_once(TRUNCATION_MARKER).expect("window");
    assert!(
        retained.len() <= DEFAULT_MAX_ITEM_PERSIST_BYTES && !head.is_empty() && !tail.is_empty()
    );
    assert!(raw.starts_with(head) && raw.ends_with(tail));
    assert_eq!(
        meta.discarded_bytes,
        Some((raw.len() - head.len() - tail.len()) as u64)
    );
    assert_eq!(probe.prompts(), 0);
    details(&mut owner, &p, row, meta, retained, HistoryStatus::Complete).await;
    host.shutdown().await;
    Ok(())
}
