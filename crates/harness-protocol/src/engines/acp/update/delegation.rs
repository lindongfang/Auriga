//! 同步观察器只关心委派身份。常规更新不构建 JSON 树。
use serde::de::{IgnoredAny, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::value::RawValue;
use std::{borrow::Cow, fmt};

/// 候选身份只表达原生字段。版本、来源和父子绑定由会话持有者核对。
pub struct Delegation<'a> {
    pub child: Cow<'a, str>,
    pub parent: Cow<'a, str>,
    pub standard: bool,
}

impl<'a> Delegation<'a> {
    /// 常规增量直接返回，候选帧只借用所需的原始片段。
    #[must_use]
    pub fn probe(raw: &'a RawValue, source: &'a str) -> Option<Self> {
        if !may_contain_delegation_escape(raw.get()) {
            return None;
        }
        #[cfg(test)]
        PROBE_COUNT.set(PROBE_COUNT.get() + 1);
        let probe: DelegationUpdateProbe<'_> = serde_json::from_str(raw.get()).ok()?;
        match decode_raw_str(probe.session_update)?.as_ref() {
            "subagent_update" => Some(Self {
                child: decode_non_empty_trimmed_str(probe.session_id)?,
                parent: Cow::Borrowed(source),
                standard: true,
            }),
            "subagent_delegated" => Some(Self {
                child: decode_non_empty_trimmed_str(probe.subagent_session_id)
                    .or_else(|| decode_non_empty_trimmed_str(probe.child_session_id))?,
                parent: decode_non_empty_trimmed_str(probe.parent_session_id)
                    .unwrap_or(Cow::Borrowed(source)),
                standard: false,
            }),
            _ => None,
        }
    }
}

#[cfg(test)]
std::thread_local! { static PROBE_COUNT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

#[derive(Deserialize)]
struct Decoded<'a>(#[serde(borrow)] Cow<'a, str>);

fn decode_raw_str<'a>(raw: Option<&'a RawValue>) -> Option<Cow<'a, str>> {
    Some(serde_json::from_str::<Decoded<'a>>(raw?.get()).ok()?.0)
}

fn decode_non_empty_trimmed_str(raw: Option<&RawValue>) -> Option<Cow<'_, str>> {
    let decoded = decode_raw_str(raw)?;
    match decoded {
        Cow::Borrowed(s) => {
            let trimmed = s.trim();
            (!trimmed.is_empty()).then_some(Cow::Borrowed(trimmed))
        }
        Cow::Owned(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                None
            } else if trimmed.len() == s.len() {
                Some(Cow::Owned(s))
            } else {
                Some(Cow::Owned(trimmed.to_owned()))
            }
        }
    }
}

/// 委派类型的字节预筛。
/// 仅当存在 `"subagent_"` 或存在除 ANSI ESC (`\u001b` / `\u001B`) 之外的 `\u00` 转义时返回 `true`。
#[must_use]
fn may_contain_delegation_escape(raw: &str) -> bool {
    if raw.contains("subagent_") {
        return true;
    }
    let bytes = raw.as_bytes();
    let mut i = 0_usize;
    while i + 3 < bytes.len() {
        if bytes[i] == b'\\' && bytes[i + 1] == b'u' && bytes[i + 2] == b'0' && bytes[i + 3] == b'0'
        {
            if i + 5 < bytes.len() && bytes[i + 4] == b'1' && matches!(bytes[i + 5], b'b' | b'B') {
                i += 6;
                continue;
            }
            return true;
        }
        i += 1;
    }
    false
}

/// 手动实现 JSON last-wins 语义与未知字段零分配跳过的委托探针。
struct DelegationUpdateProbe<'a> {
    session_update: Option<&'a RawValue>,
    session_id: Option<&'a RawValue>,
    subagent_session_id: Option<&'a RawValue>,
    child_session_id: Option<&'a RawValue>,
    parent_session_id: Option<&'a RawValue>,
}

impl<'de> Deserialize<'de> for DelegationUpdateProbe<'de> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ProbeVisitor;

        impl<'de> Visitor<'de> for ProbeVisitor {
            type Value = DelegationUpdateProbe<'de>;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("JSON object for delegation update probe")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut probe = DelegationUpdateProbe {
                    session_update: None,
                    session_id: None,
                    subagent_session_id: None,
                    child_session_id: None,
                    parent_session_id: None,
                };
                while let Some(Decoded(key)) = map.next_key::<Decoded<'de>>()? {
                    match key.as_ref() {
                        "sessionUpdate" => probe.session_update = Some(map.next_value()?),
                        "sessionId" => probe.session_id = Some(map.next_value()?),
                        "subagentSessionId" => probe.subagent_session_id = Some(map.next_value()?),
                        "childSessionId" => probe.child_session_id = Some(map.next_value()?),
                        "parentSessionId" => probe.parent_session_id = Some(map.next_value()?),
                        _ => {
                            let _: IgnoredAny = map.next_value()?;
                        }
                    }
                }
                Ok(probe)
            }
        }

        deserializer.deserialize_map(ProbeVisitor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engines::acp::update::{Update, UpdateKind};

    #[test]
    fn ndc_004_common_large_updates_skip_probe_and_last_key_controls_both_views() {
        for size in [64, 128, 512] {
            let data = r"\u001b\u001B\u4e2d".repeat(size * 1024 / 18);
            let common =
                format!(r#""sessionUpdate":"agent_message_chunk","content":{{"text":"{data}"}}"#);
            let raw = RawValue::from_string(format!("{{{common}}}")).unwrap();
            let before = PROBE_COUNT.get();
            assert!(Delegation::probe(&raw, "root").is_none());
            assert_eq!(PROBE_COUNT.get(), before);
            let full = Update::parse(&raw).unwrap();
            assert!(full.text().is_some_and(|s| s.starts_with("\x1b\x1b中")));
            let child = r#""\u0073essionUpdate":"\u0073ubagent_update","sessionId":" x\u0031 ","parentSessionId":"other""#;
            for (fields, expected) in [
                (format!("{common},{child}"), true),
                (format!("{child},{common}"), false),
            ] {
                let raw = RawValue::from_string(format!("{{{fields}}}")).unwrap();
                let fast = Delegation::probe(&raw, "root");
                let full = Update::parse(&raw).unwrap();
                assert_eq!(fast.is_some(), expected);
                assert_eq!(full.kind() == UpdateKind::StandardChild, expected);
                if let Some(d) = fast {
                    assert!(
                        d.standard
                            && d.child == "x1"
                            && d.parent == "root"
                            && Some(d.child.as_ref()) == full.standard_child()
                    );
                }
            }
            assert_eq!(PROBE_COUNT.get(), before + 2);
        }
    }

    #[test]
    fn ndc_004_legacy_aliases_and_invalid_identifiers_match_full_view() {
        for (fields, expected) in [
            (
                r#""subagentSessionId":"first","childSessionId":"second""#,
                Some(("first", "root")),
            ),
            (
                r#""subagentSessionId":42,"childSessionId":" second ","parentSessionId":" parent ""#,
                Some(("second", "parent")),
            ),
            (
                r#""subagentSessionId":"  ","childSessionId":"child","parentSessionId":null"#,
                Some(("child", "root")),
            ),
            (
                r#""subagentSessionId":"x","\u0073ubagentSessionId":null,"meta":{"childSessionId":"noise"}"#,
                None,
            ),
            (r#""subagentSessionId":[],"childSessionId":true"#, None),
        ] {
            let raw = RawValue::from_string(format!(
                r#"{{"sessionUpdate":"subagent_delegated",{fields}}}"#
            ))
            .unwrap();
            let fast = Delegation::probe(&raw, "root");
            let full = Update::parse(&raw).unwrap();
            assert!(fast.as_ref().is_none_or(|d| !d.standard));
            assert!(
                fast.as_ref().map(|d| (d.child.as_ref(), d.parent.as_ref())) == expected,
                "fast identity"
            );
            assert!(
                full.legacy_child()
                    .map(|id| (id, full.legacy_parent("root")))
                    == expected,
                "full identity"
            );
        }
    }
}
