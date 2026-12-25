//! Cold reader deliberately has no fixture, hash, body length or generator.
mod d18;
use auriga_protocol::{HISTORY_DETAIL_BYTES, HistoryDetailParams, HistoryField, HistoryStatus};
use auriga_transcript_store::performance;
use d18::{Check, Locator};
use std::io::{self, Read, Write};

fn main() -> Check {
    if std::env::args().nth(1).as_deref() != Some("--d18") {
        return Ok(());
    }
    let mut input = Vec::new();
    io::stdin().lock().take(1025).read_to_end(&mut input)?;
    assert!(input.len() <= 1024);
    let loc: Locator = serde_json::from_slice(&input)?;
    let store = d18::open(false)?;
    performance::begin();
    assert!(d18::committed(&store, &loc.root)? == loc);
    let (writes, decoded) = performance::finish();
    assert!(writes.is_empty() && decoded == 0);
    let view = store.history_view(&loc.root)?.ok_or("missing view")?;
    let mut output = io::stdout().lock();
    for (row, field) in [
        (0, HistoryField::Message),
        (0, HistoryField::ToolInput),
        (0, HistoryField::ToolOutput),
        (1, HistoryField::Message),
    ] {
        let (key, revision) = &loc.items[row];
        let mut offset = 0;
        loop {
            performance::begin();
            let (bytes, next, status) = view.detail(&HistoryDetailParams {
                session_id: loc.root.clone(),
                generation: loc.generation,
                subagent_session_id: None,
                item_key: key.clone(),
                field,
                revision: revision.clone(),
                offset,
            })?;
            let (writes, decoded) = performance::finish();
            assert!(writes.is_empty() && decoded == bytes.len() && decoded <= HISTORY_DETAIL_BYTES);
            assert!(!bytes.is_empty() && bytes.len() <= HISTORY_DETAIL_BYTES);
            assert!(offset < 1024 * 1024);
            let end = offset + u64::try_from(bytes.len())?;
            assert!(next.is_none_or(|n| n == end));
            let header = serde_json::json!({"item":key,"revision":revision,"field":field,
                "offset":offset,"len":bytes.len(),"next":next,"decoded":decoded,"status":status});
            writeln!(output, "{header}")?;
            output.write_all(&bytes)?;
            assert_eq!(status, HistoryStatus::Complete);
            if next.is_none() {
                break;
            }
            offset = end;
        }
    }
    drop(view);
    store.shutdown()?;
    drop(store);
    output.write_all(b"D18/COLD/END/v1")?;
    output.flush()?;
    Ok(())
}
