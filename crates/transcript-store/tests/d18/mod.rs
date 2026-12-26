//! Shared test protocol. Only committed identifiers cross the writer / reader boundary.
use auriga_protocol::{HistoryField, HistoryStatus, TimelineGeneration, TimelineItemKind};
use auriga_transcript_store::{TranscriptStore, TranscriptStoreConfig};
use serde::{Deserialize, Serialize};
use std::{env, fs};

pub type Check<T = ()> = Result<T, Box<dyn std::error::Error>>;

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Locator {
    pub root: String,
    pub generation: TimelineGeneration,
    pub items: [(String, String); 2],
}

pub fn open(writer: bool) -> Check<TranscriptStore> {
    let cwd = env::current_dir()?;
    assert!(
        cwd.file_name()
            .and_then(|v| v.to_str())
            .is_some_and(|s| s.starts_with("d18-store-"))
    );
    let data = cwd.join("store");
    if writer {
        fs::create_dir(&data)?;
    }
    let db = data.join("transcript.db");
    if !writer {
        assert!(fs::symlink_metadata(&data)?.is_dir());
        assert!(fs::symlink_metadata(&db)?.is_file());
        assert!(fs::symlink_metadata(data.join("blobs"))?.is_dir());
    }
    Ok(TranscriptStore::open(
        db,
        data.join("blobs"),
        TranscriptStoreConfig::default(),
    )?)
}

pub fn committed(store: &TranscriptStore, root: &str) -> Check<Locator> {
    let state = store.recovery_snapshot(root)?;
    let water = state.watermark.ok_or("missing watermark")?;
    assert!(!state.is_dirty && !water.has_write_gap && water.last_event_seq == 15);
    let view = store.history_view(root)?.ok_or("missing snapshot")?;
    assert!(
        !view.gap && view.generation == water.generation && view.boundary == water.last_event_seq
    );
    let mut rows = Vec::new();
    let next = view.scan(None, true, (0, 0), (0, u32::MAX), |row| {
        rows.push(row);
        rows.len() <= 2
    })?;
    assert!(next.is_none());
    let [tool, unknown] = rows.as_slice() else {
        return Err("item count".into());
    };
    for (row, kind) in [
        (tool, TimelineItemKind::ToolCall),
        (unknown, TimelineItemKind::Unknown),
    ] {
        assert!(row.root_session_id == root && row.generation == water.generation);
        assert!(row.subagent_session_id.is_none() && row.is_complete && row.kind == kind);
    }
    for row in [tool, unknown] {
        assert!(
            row.text.len() <= 1024
                && row
                    .original_body
                    .is_some_and(|(len, restricted)| !restricted && len > row.text.len() as u64)
        );
        assert!(view.fulltext_origins(row)?.has(HistoryField::Message));
    }
    let display = tool.display.as_deref().ok_or("missing display")?;
    for (field, value, marker) in [
        (HistoryField::ToolInput, &display.input, &display.input_loss),
        (
            HistoryField::ToolOutput,
            &display.output,
            &display.output_loss,
        ),
    ] {
        assert!(view.fulltext_origins(tool)?.has(field));
        let len = value.as_ref().ok_or("missing preview")?.len();
        let src = marker.as_ref().ok_or("missing original")?;
        assert!(len <= 1024 && src.raw_bytes.is_some_and(|bytes| bytes > len as u64));
        assert!(src.field == field && src.status == HistoryStatus::Available);
        assert!(
            src.discarded_bytes.is_none()
                && src.discarded_from.is_none()
                && src.discarded_through.is_none()
        );
    }
    Ok(Locator {
        root: root.to_owned(),
        generation: water.generation,
        items: [
            (tool.item_key.clone(), tool.revision()),
            (unknown.item_key.clone(), unknown.revision()),
        ],
    })
}
