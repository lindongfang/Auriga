//! 工具输入、输出是独立快照。省略字段保留最近已知事实。
use super::{TRUNCATION_MARKER, truncate_head_tail};
use auriga_protocol::{DisplayFacts, HistoryField, HistoryFieldRef, HistoryStatus};

pub(super) fn merge(
    old: Option<Box<DisplayFacts>>,
    new: Option<Box<DisplayFacts>>,
) -> Option<Box<DisplayFacts>> {
    let Some(mut current) = new else { return old };
    if let Some(old) = old {
        if current.input.is_none() {
            current.input_loss = old.input_loss;
        }
        if current.output.is_none() {
            current.output_loss = old.output_loss;
        }
        current.reasoning_source = current.reasoning_source.or(old.reasoning_source);
        current.block_index = current.block_index.or(old.block_index);
        current.format = current.format.or(old.format);
        current.call_id = current.call_id.or(old.call_id);
        current.category = current.category.or(old.category);
        current.target = current.target.or(old.target);
        current.status = current.status.or(old.status);
        current.exit_code = current.exit_code.or(old.exit_code);
        current.input = current.input.or(old.input);
        current.output = current.output.or(old.output);
        current.started_at_ms = current.started_at_ms.or(old.started_at_ms);
        current.ended_at_ms = current.ended_at_ms.or(old.ended_at_ms);
        current.first_output_at_ms = current.first_output_at_ms.or(old.first_output_at_ms);
        current.size_decimal = current.size_decimal.or(old.size_decimal);
        current.fingerprint = current.fingerprint.or(old.fingerprint);
        current.model = current.model.or(old.model);
        current.effort = current.effort.or(old.effort);
        current.failure_names = current.failure_names.or(old.failure_names);
        current.test_count = current.test_count.or(old.test_count);
        current.files = current.files.or(old.files);
    }
    Some(current)
}

pub(super) fn bounded(
    mut display: Option<Box<DisplayFacts>>,
    limit: usize,
    seq: u64,
    cold: bool,
) -> Option<Box<DisplayFacts>> {
    let facts = display.as_mut()?;
    for (field, text, loss) in [
        (
            HistoryField::ToolInput,
            &mut facts.input,
            &mut facts.input_loss,
        ),
        (
            HistoryField::ToolOutput,
            &mut facts.output,
            &mut facts.output_loss,
        ),
    ] {
        let Some(raw) = text else { continue };
        if raw.len() <= limit {
            continue;
        }
        let (preview, dropped) = truncate_head_tail(raw, limit);
        let from = if limit <= TRUNCATION_MARKER.len() {
            preview.len()
        } else {
            raw.floor_char_boundary((limit - TRUNCATION_MARKER.len()) * 40 / 100)
        };
        let remaining = raw.len() as u64 - dropped;
        let original = loss
            .as_ref()
            .and_then(|v| v.raw_bytes)
            .unwrap_or(raw.len() as u64);
        let missing = original.saturating_sub(remaining);
        *loss = Some(HistoryFieldRef {
            field,
            revision: seq.to_string(),
            status: if cold {
                HistoryStatus::Compacted
            } else {
                HistoryStatus::Truncated
            },
            raw_bytes: Some(original),
            discarded_bytes: Some(missing),
            discarded_from: Some(from as u64),
            discarded_through: Some((from as u64).saturating_add(missing).saturating_sub(1)),
        });
        *raw = preview;
    }
    display
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trns_034_independent_tool_windows() {
        let input = format!("头{TRUNCATION_MARKER}{}末", "测".repeat(500));
        let facts = Box::new(DisplayFacts {
            input: Some(input.clone()),
            output: Some("small".into()),
            ..Default::default()
        });
        let Some(mut first) = bounded(Some(facts), 256, 9, false) else {
            panic!("missing facts")
        };
        assert_eq!(first.output.as_deref(), Some("small"));
        assert!(first.output_loss.is_none());
        let loss = first.input_loss.clone();
        let Some(meta) = loss.as_ref() else {
            panic!("missing loss")
        };
        assert_eq!(meta.raw_bytes, Some(input.len() as u64));
        assert_eq!(
            meta.discarded_bytes,
            Some(
                (input.len() + TRUNCATION_MARKER.len()
                    - first.input.as_deref().unwrap_or_default().len()) as u64
            )
        );
        first.status = Some("ok".into());
        let next = merge(
            Some(first),
            Some(Box::new(DisplayFacts {
                output: Some("x".repeat(800)),
                ..Default::default()
            })),
        );
        let Some(second) = bounded(next, 256, 10, false) else {
            panic!("missing facts")
        };
        assert_eq!(second.input_loss, loss);
        assert!(second.output_loss.is_some());
        assert_eq!(second.status.as_deref(), Some("ok"));
    }
}
