//! ACP 原生计划条目及 Markdown 复选框。
use super::{extract_acp_text_from_value, non_empty_trimmed};
use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StepStatus {
    Pending,
    InProgress,
    Completed,
    Unknown,
}
pub struct Step {
    pub id: Option<String>,
    pub text: String,
    pub status: StepStatus,
}
pub struct Plan {
    pub title: Option<String>,
    pub items: Vec<Step>,
    pub markdown: bool,
}

fn parse_acp_plan_status(raw: Option<&str>) -> StepStatus {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return StepStatus::Pending;
    };
    match s.to_ascii_lowercase().as_str() {
        "pending" | "todo" | "not_started" => StepStatus::Pending,
        "in_progress" | "inprogress" | "running" | "active" => StepStatus::InProgress,
        "completed" | "done" => StepStatus::Completed,
        _ => StepStatus::Unknown,
    }
}

fn parse_markdown_checklist(raw: &str) -> Vec<Step> {
    let mut items = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        let rest_and_status = if let Some(rest) = trimmed
            .strip_prefix("- [ ] ")
            .or_else(|| trimmed.strip_prefix("* [ ] "))
        {
            Some((StepStatus::Pending, rest))
        } else {
            trimmed
                .strip_prefix("- [x] ")
                .or_else(|| trimmed.strip_prefix("- [X] "))
                .or_else(|| trimmed.strip_prefix("* [x] "))
                .or_else(|| trimmed.strip_prefix("* [X] "))
                .map(|rest| (StepStatus::Completed, rest))
        };
        if let Some((status, rest)) = rest_and_status {
            let text = rest.trim();
            if !text.is_empty() {
                let id = None;
                items.push(Step {
                    id,
                    text: text.to_owned(),
                    status,
                });
            }
        }
    }
    items
}

pub(super) fn parse(val: &Value) -> Option<Plan> {
    let plan_obj = val.get("plan").and_then(Value::as_object);
    let get_field = |key: &str| -> Option<&Value> {
        plan_obj
            .and_then(|obj| obj.get(key))
            .or_else(|| val.get(key))
    };

    let title = non_empty_trimmed(get_field("title"))
        .or_else(|| non_empty_trimmed(get_field("explanation")))
        .or_else(|| non_empty_trimmed(get_field("summary")))
        .map(str::to_owned);

    let entries_opt = get_field("entries")
        .or_else(|| get_field("items"))
        .or_else(|| get_field("steps"))
        .and_then(Value::as_array);

    if let Some(entries) = entries_opt {
        let mut items = Vec::with_capacity(entries.len());
        for entry in entries {
            let Some(text) = entry
                .get("content")
                .and_then(|c| c.as_str().or_else(|| c.get("text").and_then(Value::as_str)))
                .or_else(|| entry.get("text").and_then(Value::as_str))
                .or_else(|| entry.get("step").and_then(Value::as_str))
                .or_else(|| entry.get("title").and_then(Value::as_str))
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let id = non_empty_trimmed(entry.get("id")).map(str::to_owned);
            let status = parse_acp_plan_status(entry.get("status").and_then(Value::as_str));
            items.push(Step {
                id,
                text: text.to_owned(),
                status,
            });
        }
        return Some(Plan {
            title,
            items,
            markdown: false,
        });
    }
    let raw_text = plan_obj
        .and_then(|obj| obj.get("content").and_then(Value::as_str))
        .map(str::to_owned)
        .or_else(|| extract_acp_text_from_value(val, false));
    let items = parse_markdown_checklist(&raw_text?);
    (!items.is_empty()).then_some(Plan {
        title,
        items,
        markdown: true,
    })
}
