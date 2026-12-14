//! 只回放离线展示正文；本测不读取配置或原生会话，不启动驱动。
use super::{TempTestDir, history_entry};
use auriga_control_plane::ports::snapshot::SnapshotReadSource;
use auriga_node::test_support::HostSnapshotReadAdapter;
use auriga_protocol::{
    HistoryDetailParams, HistoryField, SessionHistoryPageParams, TimelineEventStamp,
    TimelineGeneration, TimelineItemKind,
};
use auriga_transcript_store::{TranscriptStore, WriteAcceptance, performance};
use base64::{Engine, engine::general_purpose::STANDARD};
use rusqlite::Connection;
use std::{collections::HashSet, fs, num::NonZeroU64, sync::Arc, time::Instant};

const CHUNK: usize = 64 * 1024;

pub(super) fn run() {
    let external = std::env::var_os("AURIGA_TRANSCRIPT_SAMPLE").map(|file| {
        let path = std::path::Path::new(&file);
        assert!(
            path.is_absolute() && path.is_file(),
            "需要脱敏 UTF-8 正文的绝对路径"
        );
        let text = fs::read_to_string(path).expect("脱敏 UTF-8 正文");
        assert!(!text.is_empty(), "样本为空");
        text
    });
    let mut seed = 0x5eed_u32;
    let corpus: String = (0..256 * CHUNK)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            char::from(32 + u8::try_from((seed >> 16) % 95).expect("ASCII"))
        })
        .collect();
    for round in 1..=5 {
        let small = sample(&corpus[..128 * CHUNK], round, "8MiB");
        let large = sample(&corpus, round, "16MiB");
        assert!(small > 0 && large * 2 <= small * 5, "正文物理写放大");
        if let Some(text) = external.as_ref() {
            sample(text, round, "redacted");
        }
    }
    if external.is_none() {
        println!("TRNS-038 synthetic_only=true real_sample=missing");
    }
}

fn account(db: &Connection) -> rusqlite::Result<()> {
    for (category, sql) in [
        (
            "sqlite",
            "SELECT name,sum(pgsize) FROM dbstat GROUP BY name ORDER BY name",
        ),
        (
            "blob",
            "SELECT storage_kind,sum(byte_len) FROM blobs GROUP BY storage_kind",
        ),
    ] {
        let mut stmt = db.prepare(sql)?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let name: String = row.get(0)?;
            let bytes: i64 = row.get(1)?;
            println!("category={category} name={name} bytes={bytes}");
        }
    }
    Ok(())
}

fn sample(body: &str, round: u32, label: &str) -> u64 {
    let tmp = TempTestDir::new("profile");
    let open = || {
        Arc::new(
            TranscriptStore::open(
                tmp.sub("t.db"),
                tmp.sub("blobs"),
                auriga_transcript_store::TranscriptStoreConfig::default(),
            )
            .expect("store"),
        )
    };
    let g = TimelineGeneration::new(42, 3);
    let store = open();
    let (n, bytes, segments) = write_batches(&store, g, body);
    let wal = fs::metadata(tmp.sub("t.db-wal")).map_or(0, |m| m.len());
    let db =
        Connection::open_with_flags(store.db_path(), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .expect("db");
    account(&db).expect("page accounting");
    drop(db);
    store.shutdown().expect("close");
    drop(store);
    let owner = Arc::new(());
    let start = Instant::now();
    let reopened = open();
    let reader = HostSnapshotReadAdapter::new(reopened.clone());
    performance::begin();
    let page = reader
        .bound_page(
            Arc::downgrade(&owner),
            &SessionHistoryPageParams {
                session_id: "r".into(),
                generation: Some(g),
                subagent_session_id: None,
                direction: None,
                cursor_turn: None,
                turns_per_page: Some(10),
                recovery_after_seq: None,
                target_seq: None,
                expanded_scopes: None,
                continuation: None,
                recovery_id: None,
            },
        )
        .expect("first page");
    let page_bytes = serde_json::to_vec(&page).expect("serialize").len();
    let elapsed = start.elapsed();
    let page_decoded = performance::finish().1;
    let mut peak = 0;
    let mut detail_bytes = 0;
    if let Some(field) = page.items[0].details.as_ref().and_then(|v| v.first()) {
        let mut p = HistoryDetailParams {
            session_id: "r".into(),
            generation: g,
            subagent_session_id: None,
            item_key: "1".into(),
            field: HistoryField::Message,
            revision: field.revision.clone(),
            offset: 0,
        };
        let mut current = 0;
        loop {
            performance::begin();
            let result = reader.detail(Arc::downgrade(&owner), &p).expect("detail");
            peak = peak.max(performance::finish().1);
            detail_bytes = detail_bytes.max(result.data_base64.len());
            let part = STANDARD.decode(result.data_base64).expect("decode");
            let end = current + part.len();
            assert!(
                body.as_bytes().get(current..end) == Some(part.as_slice()),
                "正文分段内容不匹配"
            );
            current = end;
            let Some(offset) = result.next_offset else {
                break;
            };
            assert_eq!(offset, current as u64);
            p.offset = offset;
        }
        assert_eq!(current, body.len());
    } else {
        assert!(page.items[0].text == body, "历史正文不匹配");
    }
    println!(
        "TRNS-038 label={label} round={round} raw={} batches={n} writes_bytes={bytes} segments={} sealed_rewrites=0 wal={wal} page_wire={page_bytes} page_decoded={page_decoded} detail_base64_peak={detail_bytes} detail_decoded_peak={peak} host_page_us={}",
        body.len(),
        segments,
        elapsed.as_micros()
    );
    assert!(page_decoded <= 1024 * 1024 && peak <= 128 * 1024);
    assert!(
        elapsed <= std::time::Duration::from_millis(200),
        "宿主首屏已超时"
    );
    reopened.shutdown().expect("close");
    bytes
}

fn write_batches(store: &TranscriptStore, g: TimelineGeneration, body: &str) -> (u64, u64, usize) {
    let mut rest = body;
    let mut n = 0_u64;
    let mut bytes = 0_u64;
    let mut sealed = HashSet::new();
    while !rest.is_empty() {
        let (piece, tail) = rest.split_at(rest.floor_char_boundary(CHUNK.min(rest.len())));
        rest = tail;
        n += 1;
        let mut item = history_entry(g, 1);
        item.delta.kind = TimelineItemKind::AssistantMessage;
        item.delta.text_delta = Some(piece.to_owned());
        item.delta.is_complete = rest.is_empty();
        if n > 1 {
            item.stamp = TimelineEventStamp::try_in_place_update(
                g,
                NonZeroU64::new(n).expect("seq"),
                NonZeroU64::MIN,
            )
            .expect("stamp");
        }
        performance::begin();
        assert_eq!(
            store.append_delta(item).expect("append"),
            WriteAcceptance::Queued
        );
        store.flush_session_clean("r").expect("barrier");
        let (writes, _) = performance::finish();
        for (id, size) in writes {
            if id.starts_with("tz-seg-") {
                assert!(sealed.insert(id), "封存段被重复写入");
            }
            bytes += size;
        }
    }
    (n, bytes, sealed.len())
}
