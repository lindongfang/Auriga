//! Fixed synthetic data only, supplied over stdin by testing/d18/store.mjs.
mod d18;
use auriga_protocol::{DeltaMergeMode, TimelineEventStamp, TimelineGeneration};
use auriga_transcript_store::{TranscriptDeltaEntry, WriteAcceptance};
use d18::Check;
use std::{
    io::{self, Read},
    num::NonZeroU64,
};

fn field(input: &mut impl Read) -> Check<String> {
    let mut bytes = vec![0; 700_022];
    input.read_exact(&mut bytes)?;
    Ok(String::from_utf8(bytes)?)
}

fn main() -> Check {
    if std::env::args().nth(1).as_deref() != Some("--d18") {
        return Ok(());
    }
    let mut input = io::stdin().lock();
    let tool = field(&mut input)?;
    let facts = serde_json::json!({"input": field(&mut input)?, "output": field(&mut input)?});
    let unknown = field(&mut input)?;
    assert_eq!(input.read(&mut [0])?, 0);
    let boot = auriga_platform::random::generate_host_boot_id()?;
    let generation = TimelineGeneration::new(boot, 1);
    let root = format!("d18-{boot:016x}");
    let store = d18::open(true)?;
    assert!(store.recovery_snapshot(&root)?.watermark.is_none());
    store.mark_session_active(&root)?;
    for (key, kind, event, anchor, body) in [
        ("d18-tool", "tool_call", 10, 8, tool),
        ("d18-unknown", "unknown", 15, 12, unknown),
    ] {
        let mut delta = serde_json::json!({
            "itemKey": key, "kind": kind, "turnIndex": 0, "isComplete": true, "textDelta": body
        });
        if kind == "tool_call" {
            delta["display"] = facts.clone();
        }
        let stamp = TimelineEventStamp::try_in_place_update(
            generation,
            NonZeroU64::new(event).ok_or("event")?,
            NonZeroU64::new(anchor).ok_or("anchor")?,
        )?;
        let entry = TranscriptDeltaEntry {
            root_session_id: root.clone(),
            stamp,
            merge_mode: DeltaMergeMode::Replace,
            delta: serde_json::from_value(delta)?,
        };
        assert_eq!(store.append_delta(entry)?, WriteAcceptance::Queued);
    }
    store.flush_session_clean(&root)?;
    let loc = d18::committed(&store, &root)?;
    assert_eq!(loc.generation, generation);
    store.shutdown()?;
    drop(store);
    serde_json::to_writer(io::stdout().lock(), &loc)?;
    Ok(())
}
