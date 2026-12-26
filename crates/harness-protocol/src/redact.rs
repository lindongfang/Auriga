use crate::*;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::value::RawValue;
use std::fmt::Debug;
use tokio_util::sync::CancellationToken;

mod acp;
mod codex;
mod interaction;
mod transport;

fn decode<T: DeserializeOwned>(wire: &str) -> T {
    serde_json::from_str(wire).unwrap_or_else(|_| panic!("invalid synthetic fixture"))
}

fn encoded(value: &impl Serialize, wire: &str) {
    let bytes = serde_json::to_vec(value).expect("serialize fixture");
    assert!(bytes == wire.as_bytes(), "wire bytes changed");
}

fn safe(text: &str) {
    let lower = text.to_ascii_lowercase();
    for marker in ["hdz", "xqp", "900719925474099", "76543210", "61928374"] {
        assert!(!lower.contains(marker), "sensitive field exposed");
    }
}

pub(crate) fn check_error(error: &DriverError, expected: DriverErrorHint) {
    assert_eq!(error.risk_hint(), expected);
    let mut current: Option<&dyn std::error::Error> = Some(error);
    while let Some(cause) = current {
        let display = cause.to_string();
        assert!(!display.chars().any(char::is_control), "unsafe error text");
        safe(&display);
        safe(&format!("{cause:?}"));
        safe(&format!("{cause:#?}"));
        current = cause.source();
    }
}

fn summary(value: &impl Debug, expected: &str) -> [String; 4] {
    let nested = [Some(Ok::<_, ()>(value))];
    let output = [
        format!("{value:?}"),
        format!("{value:#?}"),
        format!("{nested:?}"),
        format!("{nested:#?}"),
    ];
    for text in &output {
        safe(text);
        assert!(text.contains(expected), "missing safe category");
    }
    output
}

fn roundtrip<T: DeserializeOwned + Serialize + Debug>(wire: &str, category: &str) -> T {
    let value: T = decode(wire);
    encoded(&value, wire);
    let output = summary(&value, category);
    let changed: T = decode(&wire.replace("hdz", "xqp"));
    assert!(
        output == summary(&changed, category),
        "summary depends on field content"
    );
    encoded(&value, wire);
    value
}
