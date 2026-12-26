use super::*;
use serde_json::{Value, json};

fn observe(input: Value) -> SessionModes {
    let mut extra: BTreeMap<String, Box<RawValue>> = serde_json::from_value(input).unwrap();
    extra.insert(
        "extension".into(),
        RawValue::from_string("900719925474099312345".into()).unwrap(),
    );
    let before = serde_json::to_string(&extra).unwrap();
    let result = SessionModes::observe(AcpProtocolGeneration::V1, &extra);
    assert_eq!(serde_json::to_string(&extra).unwrap(), before);
    assert!(
        SessionModes::observe(AcpProtocolGeneration::V2, &extra)
            .choices
            .is_empty()
    );
    result
}

fn row(options: &Value) -> Value {
    json!({"category":"mode","type":"select","id":"workflow","currentValue":"b","options":options})
}

fn legacy() -> Value {
    json!({"availableModes":[{"id":"a","name":"First"},{"id":"b","name":"Second"}],"currentModeId":"b"})
}

#[test]
fn acp_090_session_modes_sources() {
    let flat = json!([{"value":"a","name":"First"},{"value":"b","name":"Second"}]);
    let grouped = json!([{"group":"one","name":"1","options":[flat[0]]},{"group":"two","name":"2","options":[flat[1]]}]);
    let old = observe(json!({"modes":legacy()}));
    for options in [flat, grouped] {
        let snapshot = observe(json!({"configOptions":[row(&options)]}));
        assert_eq!(
            snapshot.choices,
            [("a".into(), "First".into()), ("b".into(), "Second".into())]
        );
        assert_eq!(snapshot.current.as_deref(), Some("b"));
        assert_eq!(snapshot.config_id.as_deref(), Some("workflow"));
        assert_eq!(snapshot.choices, old.choices);
        assert_eq!(snapshot.current, old.current);
    }
    assert!(old.config_id.is_none());
}

#[test]
fn acp_091_conflicting_sources() {
    let mut first = row(&json!([
        {"group":"g1","options":[{"value":"c","name":"C"},{"value":"b"}]},
        {"group":"g2","options":[{"value":"c","name":"duplicate"},{"value":"d"}]}
    ]));
    let second = row(&json!([{"value":"e"}]));
    for value in [json!("d"), json!(1), json!("a"), Value::Null] {
        first["currentValue"] = value.clone();
        if value.is_null() {
            first.as_object_mut().unwrap().remove("currentValue");
        }
        let snapshot = observe(json!({"modes":legacy(),"configOptions":[first,second]}));
        assert_eq!(
            snapshot.choices,
            [
                ("c".into(), "C".into()),
                ("b".into(), "b".into()),
                ("d".into(), "d".into())
            ]
        );
        assert_eq!(snapshot.current.as_deref(), (value == "d").then_some("d"));
    }
    let four = row(&json!([{"value":"a"},{"value":"b"},{"value":"c"},{"value":"d"}]));
    let both = observe(
        json!({"modes":{"availableModes":[{"id":"a"},{"id":"b"},{"id":"c"},{"id":"d"}]},"configOptions":[four]}),
    );
    assert_eq!(both.choices.len(), 4);
    assert_eq!(both.config_id.as_deref(), Some("workflow"));
    for input in [
        json!({"modes":{"availableModes":[{"id":"a"},{"id":"A"},{"id":"a"}],"currentModeId":"b"}}),
        json!({"configOptions":[row(&json!([{"value":"a"},{"value":"A"},{"value":"a"}]))]}),
    ] {
        let snapshot = observe(input);
        assert_eq!(
            snapshot.choices,
            [("a".into(), "a".into()), ("A".into(), "A".into())]
        );
        assert!(snapshot.current.is_none());
    }

    // ACP-091：直接解析两种相反原始 JSON 顶层字段顺序，结果必须 100% 一致。
    let raw_modes_first = r#"{"modes":{"availableModes":[{"id":"a","name":"First"},{"id":"b","name":"Second"}],"currentModeId":"b"},"configOptions":[{"category":"mode","type":"select","id":"workflow","currentValue":"d","options":[{"group":"g1","options":[{"value":"c","name":"C"},{"value":"b"}]},{"group":"g2","options":[{"value":"c","name":"duplicate"},{"value":"d"}]}]},{"category":"mode","type":"select","id":"workflow-2","currentValue":"e","options":[{"value":"e"}]}]}"#;
    let raw_cfg_first = r#"{"configOptions":[{"category":"mode","type":"select","id":"workflow","currentValue":"d","options":[{"group":"g1","options":[{"value":"c","name":"C"},{"value":"b"}]},{"group":"g2","options":[{"value":"c","name":"duplicate"},{"value":"d"}]}]},{"category":"mode","type":"select","id":"workflow-2","currentValue":"e","options":[{"value":"e"}]}],"modes":{"availableModes":[{"id":"a","name":"First"},{"id":"b","name":"Second"}],"currentModeId":"b"}}"#;
    let extra_a: BTreeMap<String, Box<RawValue>> = serde_json::from_str(raw_modes_first).unwrap();
    let extra_b: BTreeMap<String, Box<RawValue>> = serde_json::from_str(raw_cfg_first).unwrap();
    let snap_a = SessionModes::observe(AcpProtocolGeneration::V1, &extra_a);
    let snap_b = SessionModes::observe(AcpProtocolGeneration::V1, &extra_b);
    assert!(snap_a == snap_b, "相反顶层字段顺序解析结果必须完全一致");
    assert_eq!(
        snap_a.choices,
        [
            ("c".into(), "C".into()),
            ("b".into(), "b".into()),
            ("d".into(), "d".into())
        ]
    );
    assert_eq!(snap_a.current.as_deref(), Some("d"));
    assert_eq!(snap_a.config_id.as_deref(), Some("workflow"));

    // ACP-091：移除全部有效 configOptions 行仅保留旧来源时，逐值回退至旧来源 [a, b] 与 current=b、config_id=None。
    for fallback_input in [
        json!({"modes":legacy(),"configOptions":[]}),
        json!({"modes":legacy(),"configOptions":[{"category":"model","type":"select","id":"m","options":[{"value":"x"}]}]}),
    ] {
        let fb = observe(fallback_input);
        assert_eq!(
            fb.choices,
            [("a".into(), "First".into()), ("b".into(), "Second".into())]
        );
        assert_eq!(fb.current.as_deref(), Some("b"));
        assert!(fb.config_id.is_none());
    }
}

#[test]
fn acp_092_unknown_options() {
    let valid = row(&json!([null,{"value":true},{"value":" "},{"value":"b","_meta":{"x":1}}]));
    for (key, value) in [
        ("category", json!("model")),
        ("category", Value::Null),
        ("type", json!("future")),
        ("id", json!("")),
        ("id", json!(7)),
        ("id", Value::Null),
        ("options", json!([])),
        ("options", json!([{"value":null}])),
    ] {
        let mut invalid = valid.clone();
        invalid["name"] = json!("mode");
        invalid["configId"] = json!("mode");
        invalid[key] = value;
        assert!(
            observe(json!({"configOptions":[invalid]}))
                .choices
                .is_empty()
        );
        assert_eq!(
            observe(json!({"configOptions":[invalid,valid]})).choices,
            [("b".into(), "b".into())]
        );
        let fallback = observe(json!({"configOptions":[invalid],"modes":legacy()}));
        assert_eq!(
            fallback.choices,
            [("a".into(), "First".into()), ("b".into(), "Second".into())]
        );
        assert_eq!(fallback.current.as_deref(), Some("b"));
        assert!(fallback.config_id.is_none());
    }
    for input in [
        json!({}),
        json!({"configOptions":[]}),
        json!({"configOptions":{},"modes":false}),
    ] {
        assert!(observe(input).choices.is_empty());
    }

    // ACP-092：核验既有 models 模型提取不受非法 configOptions 影响，且合成敏感哨兵在 Debug 输出中零泄漏。
    let sentinel = "ACP092_SYNTHETIC_SECRET_SENTINEL";
    let mixed_raw = format!(
        r#"{{"configOptions":[{{"category":"model","name":"mode","type":"select","id":"{sentinel}","options":[{{"value":"{sentinel}"}}]}},{{"category":"mode","type":"future","id":"{sentinel}","options":[{{"value":"{sentinel}"}}]}}],"models":{{"availableModels":["model-alpha","model-beta"],"currentModelId":"model-beta"}},"x_custom_ext":{{"token":"{sentinel}","big":900719925474099312345}}}}"#
    );
    let extra: BTreeMap<String, Box<RawValue>> = serde_json::from_str(&mixed_raw).unwrap();
    let before = serde_json::to_string(&extra).unwrap();
    let modes = SessionModes::observe(AcpProtocolGeneration::V1, &extra);
    assert!(modes.choices.is_empty());
    assert!(modes.current.is_none());
    assert!(modes.config_id.is_none());
    assert_eq!(serde_json::to_string(&extra).unwrap(), before);

    let discovered = super::super::AcpDiscoveredSessionConfig::from_session_extra(&extra);
    assert_eq!(discovered.models, vec!["model-alpha", "model-beta"]);
    assert_eq!(discovered.default_model.as_deref(), Some("model-beta"));
    let dbg_out = format!("{discovered:?}");
    assert!(
        !dbg_out.contains(sentinel) && !dbg_out.contains("model-alpha"),
        "AcpDiscoveredSessionConfig Debug 不得泄漏哨兵或模型明文：{dbg_out}"
    );
}
