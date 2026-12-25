//! 只识别原生决策类别。回写始终取请求持有的原始决定，分类不授予权限。

use serde_json::{Value, value::RawValue};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DecisionKind {
    Accept,
    AcceptForSession,
    Decline,
    Cancel,
    ExecPolicy,
    NetworkAllow,
    NetworkDeny,
    NetworkOther,
    Unknown,
}

impl DecisionKind {
    #[must_use]
    pub fn classify(raw: &RawValue) -> Self {
        match serde_json::from_str::<Value>(raw.get()) {
            Ok(Value::String(s)) => match s.as_str() {
                "accept" => Self::Accept,
                "acceptForSession" => Self::AcceptForSession,
                "decline" => Self::Decline,
                "cancel" => Self::Cancel,
                _ => Self::Unknown,
            },
            Ok(Value::Object(map)) if map.contains_key("acceptWithExecpolicyAmendment") => {
                Self::ExecPolicy
            }
            Ok(Value::Object(map)) => {
                let Some(inner) = map.get("applyNetworkPolicyAmendment") else {
                    return Self::Unknown;
                };
                let action = inner
                    .get("network_policy_amendment")
                    .or_else(|| inner.get("networkPolicyAmendment"))
                    .unwrap_or(inner)
                    .get("action")
                    .and_then(Value::as_str)
                    .map(str::trim);
                match action {
                    Some("allow") => Self::NetworkAllow,
                    Some("deny") => Self::NetworkDeny,
                    _ => Self::NetworkOther,
                }
            }
            _ => Self::Unknown,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ndc_008_known_decisions_unknown_actions_and_raw_extensions() {
        for (wire, kind) in [
            (r#""accept""#, DecisionKind::Accept),
            (r#""acceptFor\u0053ession""#, DecisionKind::AcceptForSession),
            (r#""decline""#, DecisionKind::Decline),
            (r#""cancel""#, DecisionKind::Cancel),
            (
                r#"{"acceptWithExecpolicyAmendment":{}}"#,
                DecisionKind::ExecPolicy,
            ),
            (
                r#"{"applyNetworkPolicyAmendment":{"network_policy_amendment":{"action":"allow"}}}"#,
                DecisionKind::NetworkAllow,
            ),
            (
                r#"{"applyNetworkPolicyAmendment":{"networkPolicyAmendment":{"action":"deny"}}}"#,
                DecisionKind::NetworkDeny,
            ),
            (
                r#"{"applyNetworkPolicyAmendment":{"action":"other"}}"#,
                DecisionKind::NetworkOther,
            ),
            (
                r#"{"future": { "n":900719925474099312345 }}"#,
                DecisionKind::Unknown,
            ),
        ] {
            let raw = RawValue::from_string(wire.into()).unwrap();
            assert_eq!(DecisionKind::classify(&raw), kind);
            assert!(raw.get() == wire, "decision changed");
        }
    }
}
