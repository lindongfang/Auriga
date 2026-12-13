use serde::{Deserialize, Serialize};

pub const FEATURE_READ_ONLY_EXTENSIONS_V1: &str = "read_only_extensions_v1";

#[derive(Clone, Copy, Hash, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ExtensionKind {
    TurnCompleted,
    TurnFailed,
    ApprovalPending,
    #[cfg_attr(test, ts(skip))]
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Copy, Hash, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ExtensionOp {
    Status,
    Enable,
    Disable,
    Grant,
    Revoke,
    #[cfg_attr(test, ts(skip))]
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionCommand {
    pub node_id: String,
    pub extension_id: String,
    pub operation: ExtensionOp,
    #[cfg_attr(test, ts(optional = nullable))]
    pub kind: Option<ExtensionKind>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS, schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ExtensionStatus {
    pub extension_id: String,
    pub version: String,
    pub subscriptions: Vec<ExtensionKind>,
    pub enabled: bool,
    pub grants: Vec<ExtensionKind>,
    pub pending: u32,
    pub received: u32,
    pub failures: u32,
    pub enqueue_errors: u32,
}
