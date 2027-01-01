use auriga_plugin_spi::{
    PluginError,
    direct::{DirectDriver, Reply},
};
use serde::Serialize;

#[derive(Clone, Serialize)]
pub struct Pending {
    pub approval_id: String,
    pub session_id: String,
    pub lease_epoch: i64,
    pub scope: &'static str,
    pub kind: String,
    pub title: String,
    pub options: Vec<String>,
    pub detail_json: String,
    pub expires_at: i64,
    #[serde(skip)]
    pub request_id: String,
    #[serde(skip)]
    pub task_id: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum NativeDecision {
    Approve,
    Deny,
    Input(String),
    Timeout,
}

impl NativeDecision {
    pub fn outcome(&self) -> &'static str {
        match self {
            Self::Approve => "approve",
            Self::Deny => "deny",
            Self::Input(_) => "input",
            Self::Timeout => "timeout",
        }
    }

    fn into_reply(self) -> Reply {
        match self {
            Self::Approve => Reply::Approve,
            Self::Input(value) => Reply::Input(value),
            Self::Timeout | Self::Deny => Reply::Deny,
        }
    }
}

impl Pending {
    pub(crate) fn deliver(
        &self,
        driver: &dyn DirectDriver,
        decision: NativeDecision,
    ) -> Result<(), PluginError> {
        driver.respond(&self.session_id, &self.request_id, decision.into_reply())
    }

    pub(crate) fn scope_for(kind: &str) -> anyhow::Result<&'static str> {
        match kind {
            "tool_call" => Ok("tool_call"),
            "select" | "editor" | "confirm" | "input" => Ok("user_input"),
            _ => anyhow::bail!("未知交互"),
        }
    }

    pub fn response(&self, decision: &str, value: Option<String>, now: i64) -> NativeDecision {
        if self.expires_at <= now {
            return NativeDecision::Timeout;
        }
        match (self.kind.as_str(), decision, value) {
            ("tool_call" | "confirm", "approve", None)
                if self.options.is_empty()
                    || self.kind == "confirm"
                    || self.options.iter().any(|opt| opt == "approve") =>
            {
                NativeDecision::Approve
            }
            ("select", "input", Some(v)) if self.options.contains(&v) => NativeDecision::Input(v),
            ("input" | "editor", "input", Some(v)) if !v.trim().is_empty() => {
                NativeDecision::Input(v)
            }
            _ => NativeDecision::Deny,
        }
    }
}
