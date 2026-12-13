use super::*;

#[test]
fn roext_003_extension_wire() {
    let mut command = serde_json::json!({"action":"read_only_extension","payload":{"nodeId":"n","extensionId":"counter","operation":"status"}});
    let parsed = serde_json::from_value::<CommandPayload>(command.clone()).unwrap();
    command["payload"]["kind"] = serde_json::Value::Null;
    assert_eq!(serde_json::to_value(parsed).unwrap(), command);
    command["payload"]["operation"] = "grant".into();
    for kind in ["turn_completed", "turn_failed", "approval_pending"] {
        command["payload"]["kind"] = kind.into();
        let parsed = serde_json::from_value::<CommandPayload>(command.clone()).unwrap();
        assert_eq!(serde_json::to_value(parsed).unwrap(), command);
    }
    command["payload"]["kind"] = "message_body".into();
    let future = serde_json::from_value::<CommandPayload>(command).unwrap();
    assert_eq!(
        serde_json::to_value(future).unwrap()["payload"]["kind"],
        "unknown"
    );
}

#[test]
fn future_extensions_normalize_inside_whole_frames() {
    let fixtures: serde_json::Value =
        serde_json::from_str(include_str!("../../tests/fixtures/v1/wire_samples.json")).unwrap();
    for op in ["future_operation", "grant", "revoke"] {
        let frame = fixtures["clientFrames"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["requestId"] == format!("ext-{op}"))
            .unwrap();
        let decoded: ClientFrame = serde_json::from_value(frame.clone()).unwrap();
        let mut expected = frame.clone();
        let key = if op == "future_operation" {
            "operation"
        } else {
            "kind"
        };
        expected["command"]["payload"][key] = "unknown".into();
        assert_eq!(serde_json::to_value(decoded).unwrap(), expected);
    }
    let frame = fixtures["serverFrames"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["requestId"] == "ext-status")
        .unwrap();
    let decoded: ServerFrame = serde_json::from_value(frame.clone()).unwrap();
    let mut expected = frame.clone();
    for field in ["subscriptions", "grants"] {
        expected["outcome"]["response"]["data"][field][1] = "unknown".into();
    }
    assert_eq!(serde_json::to_value(decoded).unwrap(), expected);
}
