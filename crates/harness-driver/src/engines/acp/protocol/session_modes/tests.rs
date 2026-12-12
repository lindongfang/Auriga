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
        assert_eq!(
            observe(json!({"configOptions":[invalid],"modes":legacy()}))
                .choices
                .len(),
            2
        );
    }
    for input in [
        json!({}),
        json!({"configOptions":[]}),
        json!({"configOptions":{},"modes":false}),
    ] {
        assert!(observe(input).choices.is_empty());
    }
}
