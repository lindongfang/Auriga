//! Transform only a verified private-source field into its negative wire projection.
use auriga_protocol::{
    HistoryField as Field, HistoryFieldRef, HistoryStatus as Status, TimelineHistoryItem as Item,
};
pub(super) fn deny_projected_field(item: &mut Item, field: Field, rev: &str) -> Result<(), ()> {
    if !matches!(field, Field::Message | Field::ToolInput | Field::ToolOutput) {
        return Err(());
    }
    let refs = item.details.get_or_insert_with(Vec::new);
    let existing = refs.iter_mut().filter(|r| r.field == field);
    let mut found = false;
    for r in existing {
        if r.revision != rev {
            return Err(());
        }
        r.status = Status::WriteGap;
        found = true;
    }
    if !found {
        refs.push(HistoryFieldRef {
            field,
            revision: rev.into(),
            status: Status::WriteGap,
            raw_bytes: None,
            discarded_bytes: None,
            discarded_from: None,
            discarded_through: None,
        });
    }
    match field {
        Field::Message => item.text.clear(),
        Field::ToolInput | Field::ToolOutput => {
            if let Some(d) = item.display.as_mut() {
                let (preview, loss) = if field == Field::ToolInput {
                    (&mut d.input, &mut d.input_loss)
                } else {
                    (&mut d.output, &mut d.output_loss)
                };
                if let Some(v) = preview {
                    v.clear();
                }
                if let Some(r) = loss {
                    r.status = Status::WriteGap;
                }
            }
        }
        _ => return Err(()),
    }
    Ok(())
}

#[cfg(test)]
mod delivery_sc6_projection {
    use super::*;
    fn item() -> Item {
        let stamp = auriga_protocol::TimelineEventStamp::try_new_anchor(
            auriga_protocol::TimelineGeneration::new(1, 1),
            std::num::NonZeroU64::MIN,
        )
        .unwrap();
        serde_json::from_value(serde_json::json!({"stamp":stamp,"itemKey":"row","turnIndex":0,"kind":"tool_call","mergeMode":"replace","isComplete":true,"text":"body","display":{"input":"input","output":"output","inputLoss":{"field":"tool_input","revision":"1-1-0","status":"available","rawBytes":5}}})).unwrap()
    }
    #[test]
    fn a_target_no_longer_contains_preview_and_sibling_field_is_unchanged() {
        let mut row = item();
        deny_projected_field(&mut row, Field::ToolInput, "1-1-0").unwrap();
        let d = row.display.as_ref().unwrap();
        assert_eq!(row.text, "body");
        assert_eq!(d.input.as_deref(), Some(""));
        assert_eq!(d.output.as_deref(), Some("output"));
        assert_eq!(d.input_loss.as_ref().unwrap().status, Status::WriteGap);
        let refs = row.details.as_ref().unwrap();
        assert_eq!(refs.len(), 1);
        assert_eq!(refs[0].status, Status::WriteGap);
        assert_eq!(refs[0].raw_bytes, None);
    }
    #[test]
    fn message_output_no_stale_preview_and_no_cross_revision_borrow() {
        let mut row = item();
        deny_projected_field(&mut row, Field::Message, "1-1-0").unwrap();
        assert!(row.text.is_empty());
        assert!(deny_projected_field(&mut row, Field::Message, "1-2-0").is_err());
        deny_projected_field(&mut row, Field::ToolOutput, "1-1-0").unwrap();
        let d = row.display.unwrap();
        assert_eq!(d.output.as_deref(), Some(""));
        assert_eq!(d.input.as_deref(), Some("input"));
    }
}
