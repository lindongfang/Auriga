//! Classifies original ACP frames without inspecting message content.
use super::{
    AcpError, RawMessage, Version,
    model::{field, text},
    strategy::update_message_id,
};
use crate::domain::history_page::FrameClass;

#[must_use]
pub fn classify(version: Version, raw: &RawMessage) -> FrameClass {
    classify_frame(version, raw).unwrap_or(FrameClass::Unclassifiable)
}

fn classify_frame(version: Version, raw: &RawMessage) -> Result<FrameClass, AcpError> {
    if raw
        .field("method")?
        .and_then(|v| v.string().ok())
        .as_deref()
        != Some("session/update")
    {
        return Ok(FrameClass::Notification);
    }
    let update = field(
        raw.field("params")?.ok_or(AcpError::InvalidMessage)?,
        "update",
    )?;
    let tag = text(field(update, "sessionUpdate")?)?;
    Ok(match tag.as_ref() {
        "user_message" | "user_message_chunk" => {
            let id = update_message_id(version, update)?;
            FrameClass::User(
                id.map(|id| id.as_str().to_owned())
                    .filter(|id| !id.is_empty()),
            )
        }
        "agent_message" | "agent_message_chunk" | "agent_thought" | "agent_thought_chunk" => {
            update_message_id(version, update)?;
            FrameClass::Assistant
        }
        "session_message" if version == Version::V2 => {
            let role = update
                .object()
                .ok_or(AcpError::InvalidMessage)?
                .get("role")?
                .and_then(|v| v.string().ok())
                .ok_or(AcpError::InvalidMessage)?;
            match role.as_str() {
                "user" => {
                    let id = update_message_id(version, update)?;
                    FrameClass::User(
                        id.map(|id| id.as_str().to_owned())
                            .filter(|id| !id.is_empty()),
                    )
                }
                "assistant" => {
                    update_message_id(version, update)?;
                    FrameClass::Assistant
                }
                _ => FrameClass::Notification,
            }
        }
        _ => FrameClass::Notification,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn frame(tag: &str, id: Option<Value>) -> RawMessage {
        let mut update = json!({"sessionUpdate":tag});
        if let Some(id) = id {
            update["messageId"] = id;
        }
        RawMessage::parse(serde_json::to_vec(&json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":update}})).unwrap()).unwrap()
    }
    #[test]
    fn history_page_classifies_negotiated_user_ids_responses_and_side_events() {
        for tag in ["user_message", "user_message_chunk"] {
            for version in [Version::V1, Version::V2] {
                assert!(
                    classify(version, &frame(tag, Some(json!("x"))))
                        == FrameClass::User(Some("x".into()))
                );
                assert!(classify(version, &frame(tag, None)) == FrameClass::User(None));
            }
            assert!(
                classify(Version::V1, &frame(tag, Some(Value::Null))) == FrameClass::User(None)
            );
            assert!(
                classify(Version::V2, &frame(tag, Some(Value::Null))) == FrameClass::Unclassifiable
            );
        }
        for tag in [
            "agent_message",
            "agent_message_chunk",
            "agent_thought",
            "agent_thought_chunk",
        ] {
            assert!(classify(Version::V1, &frame(tag, None)) == FrameClass::Assistant);
            assert!(
                classify(Version::V2, &frame(tag, Some(Value::Null))) == FrameClass::Unclassifiable
            );
        }
        for tag in ["tool_call", "tool_call_update", "state_update", "future"] {
            assert!(classify(Version::V2, &frame(tag, None)) == FrameClass::Notification);
        }
    }

    #[test]
    fn ast_wp1_red_classifies_v2_session_message_user_turn_and_preserves_v1() {
        let user_msg = RawMessage::parse(
            serde_json::to_vec(&json!({
                "jsonrpc": "2.0",
                "method": "session/update",
                "params": {
                    "sessionId": "c-1",
                    "update": {
                        "sessionUpdate": "session_message",
                        "role": "user",
                        "messageId": "m-1",
                        "content": [{"type": "text", "text": "hello"}]
                    }
                }
            }))
            .expect("valid user session_message"),
        )
        .expect("raw");
        assert!(
            classify(Version::V2, &user_msg) == FrameClass::User(Some("m-1".into())),
            "V2 session_message with user role must start a turn"
        );
        assert!(
            classify(Version::V1, &user_msg) == FrameClass::Notification,
            "V1 must not classify session_message extension as turn"
        );
    }
}
