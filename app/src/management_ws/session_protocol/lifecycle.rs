use super::{
    Id128, Map, Serialize, SessionAction, SessionProtocolError, Value, bounded_non_empty_text,
    closed, closed_with_optional, id, optional_decimal, text,
};

const MAX_SCOPE_TARGETS: usize = 512;
const MAX_DIGEST_BYTES: usize = 256;
const MAX_AUDIT_LIMIT: u64 = 100;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LifecycleMaintenanceScope {
    All,
    Metadata,
    Uploads,
    TranscriptCache,
}

fn optional_id(
    value: &Map<String, Value>,
    key: &str,
) -> Result<Option<Id128>, SessionProtocolError> {
    if !value.contains_key(key) {
        return Ok(None);
    }
    id(value.get(key)).map(Some)
}

fn bounded_text_with_limit(
    value: Option<&Value>,
    max_bytes: usize,
) -> Result<String, SessionProtocolError> {
    let raw = bounded_non_empty_text(value, true)?;
    if raw.len() > max_bytes {
        return Err(SessionProtocolError::InvalidCommand);
    }
    Ok(raw)
}

fn parse_scope_targets(value: Option<&Value>) -> Result<Vec<String>, SessionProtocolError> {
    let items = value
        .and_then(Value::as_array)
        .ok_or(SessionProtocolError::InvalidCommand)?;
    if items.is_empty() || items.len() > MAX_SCOPE_TARGETS {
        return Err(SessionProtocolError::InvalidCommand);
    }
    let mut parsed = Vec::with_capacity(items.len());
    for item in items {
        parsed.push(bounded_non_empty_text(Some(item), true)?);
    }
    Ok(parsed)
}

pub(super) fn parse_lifecycle_action(
    action: &str,
    p: &Map<String, Value>,
) -> Result<SessionAction, SessionProtocolError> {
    Ok(match action {
        "session.delete.preview" => {
            closed(p, &["targetId"])?;
            SessionAction::SessionDeletePreview {
                target_id: id(p.get("targetId"))?,
            }
        }
        "session.delete.execute" => {
            closed_with_optional(
                p,
                &["targetId", "scopeTargets", "scopeDigest"],
                &["expectedControlEpoch"],
            )?;
            SessionAction::SessionDeleteExecute {
                target_id: id(p.get("targetId"))?,
                scope_targets: parse_scope_targets(p.get("scopeTargets"))?,
                scope_digest: bounded_text_with_limit(p.get("scopeDigest"), MAX_DIGEST_BYTES)?,
                expected_control_epoch: optional_decimal(p, "expectedControlEpoch")?,
            }
        }
        "session.delete.status" => {
            closed_with_optional(p, &[], &["operationId", "requestId", "targetId"])?;
            let operation_id = optional_id(p, "operationId")?;
            let request_id = optional_id(p, "requestId")?;
            let target_id = optional_id(p, "targetId")?;
            if operation_id.is_none() && request_id.is_none() && target_id.is_none() {
                return Err(SessionProtocolError::InvalidCommand);
            }
            SessionAction::SessionDeleteStatus {
                operation_id,
                request_id,
                target_id,
            }
        }
        "session.delete.audit.list" => {
            closed_with_optional(p, &[], &["targetId", "limit", "cursor"])?;
            let target_id = optional_id(p, "targetId")?;
            let limit = optional_decimal(p, "limit")?;
            if let Some(limit) = limit
                && (limit.as_u64() == 0 || limit.as_u64() > MAX_AUDIT_LIMIT)
            {
                return Err(SessionProtocolError::InvalidCommand);
            }
            let cursor = if p.contains_key("cursor") {
                Some(bounded_text_with_limit(p.get("cursor"), MAX_DIGEST_BYTES)?)
            } else {
                None
            };
            SessionAction::SessionDeleteAuditList {
                target_id,
                limit,
                cursor,
            }
        }
        "lifecycle.maintenance.run" => {
            closed(p, &["scope"])?;
            let scope = match text(p.get("scope"))? {
                "all" => LifecycleMaintenanceScope::All,
                "metadata" => LifecycleMaintenanceScope::Metadata,
                "uploads" => LifecycleMaintenanceScope::Uploads,
                "transcript_cache" => LifecycleMaintenanceScope::TranscriptCache,
                _ => return Err(SessionProtocolError::InvalidCommand),
            };
            SessionAction::LifecycleMaintenanceRun { scope }
        }
        _ => return Err(SessionProtocolError::InvalidCommand),
    })
}
