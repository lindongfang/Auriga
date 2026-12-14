//! Versioned control database records. Only migration reads historical wire objects.
use auriga_protocol::{
    ContractErrorCategory, ElicitationCardStatus, ExtensionKind, PairingRequestStatusWire,
    RemotePeerRole, TimelineGeneration,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApprovedDevice {
    pub device_id: String,
    pub role: RemotePeerRole,
    pub auth_generation: u64,
}

#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Receipt {
    SessionCreate {
        session_id: String,
        generation: TimelineGeneration,
    },
    SessionRename {
        session_id: String,
    },
    SessionConfigUpdate {
        session_id: String,
    },
    SessionPrompt {
        session_id: String,
        run_id: String,
    },
    SessionCancel {
        accepted: bool,
    },
    SessionSteer {
        session_id: String,
        run_id: String,
        turn_id: String,
    },
    SessionFork {
        source_session_id: String,
        forked_session_id: String,
        generation: TimelineGeneration,
    },
    SessionRevert {
        session_id: String,
        generation: TimelineGeneration,
        reverted_to_turn_index: u32,
        filesystem_unchanged: bool,
    },
    SessionReview {
        session_id: String,
        run_id: String,
        generation: TimelineGeneration,
    },
    SessionArchive {
        session_id: String,
        archived: bool,
    },
    SessionDeleteHard {
        session_id: String,
        deleted: bool,
        native_delete_attempted: bool,
        native_delete_succeeded: bool,
    },
    ExternalSessionPrompt {
        session_id: String,
        generation: TimelineGeneration,
        run_id: Option<String>,
        newly_registered: bool,
    },
    ApprovalDecide {
        session_id: String,
        approval_id: String,
        applied: bool,
    },
    ElicitationRespond {
        session_id: String,
        elicitation_id: String,
        status: ElicitationCardStatus,
    },
    DeviceApprove {
        device_id: String,
        role: RemotePeerRole,
        auth_generation: u64,
    },
    DeviceRevoke {
        device_id: String,
        revoked: bool,
        auth_generation: Option<u64>,
    },
    PairingRequestDecide {
        request_id: String,
        status: PairingRequestStatusWire,
        approved_device: Option<ApprovedDevice>,
    },
    PushTargetRegister {
        push_target_id: String,
        notifier_device_id: String,
        updated_at_ms: i64,
    },
    PushTargetUnregister {
        removed: bool,
        push_target_id: Option<String>,
    },
    ReadOnlyExtension {
        extension_id: String,
        version: String,
        subscriptions: Vec<ExtensionKind>,
        enabled: bool,
        grants: Vec<ExtensionKind>,
        pending: u32,
        received: u32,
        failures: u32,
        enqueue_errors: u32,
        revision: Option<i64>,
    },
    Failure {
        category: ContractErrorCategory,
        hint: u16,
        extension: bool,
    },
    Unavailable,
}

impl std::fmt::Debug for Receipt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.kind())
    }
}

impl Receipt {
    pub(crate) fn kind(&self) -> &'static str {
        match self {
            Self::SessionCreate { .. } => "SessionCreate",
            Self::SessionRename { .. } => "SessionRename",
            Self::SessionConfigUpdate { .. } => "SessionConfigUpdate",
            Self::SessionPrompt { .. } => "SessionPrompt",
            Self::SessionCancel { .. } => "SessionCancel",
            Self::SessionSteer { .. } => "SessionSteer",
            Self::SessionFork { .. } => "SessionFork",
            Self::SessionRevert { .. } => "SessionRevert",
            Self::SessionReview { .. } => "SessionReview",
            Self::SessionArchive { .. } => "SessionArchive",
            Self::SessionDeleteHard { .. } => "SessionDeleteHard",
            Self::ExternalSessionPrompt { .. } => "ExternalSessionPrompt",
            Self::ApprovalDecide { .. } => "ApprovalDecide",
            Self::ElicitationRespond { .. } => "ElicitationRespond",
            Self::DeviceApprove { .. } => "DeviceApprove",
            Self::DeviceRevoke { .. } => "DeviceRevoke",
            Self::PairingRequestDecide { .. } => "PairingRequestDecide",
            Self::PushTargetRegister { .. } => "PushTargetRegister",
            Self::PushTargetUnregister { .. } => "PushTargetUnregister",
            Self::ReadOnlyExtension { .. }
            | Self::Failure {
                extension: true, ..
            } => "ReadOnlyExtension",
            Self::Failure { .. } => "Failure",
            Self::Unavailable => "Unavailable",
        }
    }
    pub(crate) fn decode(kind: &str, version: i64, payload: &str) -> Self {
        if version != 1 {
            return Self::Unavailable;
        }
        match serde_json::from_str::<Self>(payload) {
            Ok(value) if value.kind() == kind && value.valid() => value,
            _ => Self::Unavailable,
        }
    }
    pub(crate) fn valid(&self) -> bool {
        match self {
            Self::Failure { category, hint, .. } => {
                !matches!(
                    category,
                    ContractErrorCategory::Unknown
                        | ContractErrorCategory::InternalUnavailable
                        | ContractErrorCategory::ReceiptUnavailable
                ) && *hint <= 75
            }
            Self::SessionCancel { accepted } => *accepted,
            Self::DeviceApprove { role, .. } => *role != RemotePeerRole::Unknown,
            Self::ElicitationRespond { status, .. } => *status != ElicitationCardStatus::Unknown,
            Self::PairingRequestDecide {
                status,
                approved_device,
                ..
            } => {
                *status != PairingRequestStatusWire::Unknown
                    && approved_device
                        .as_ref()
                        .is_none_or(|d| d.role != RemotePeerRole::Unknown)
            }
            Self::ReadOnlyExtension {
                subscriptions,
                grants,
                ..
            } => {
                !subscriptions.contains(&ExtensionKind::Unknown)
                    && !grants.contains(&ExtensionKind::Unknown)
            }
            _ => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn check(kind: &str, fields: &Value, expected: &Receipt, enum_paths: &[&str]) {
        let fixture = json!({ (kind): fields });
        let decode = |value: &Value| Receipt::decode(kind, 1, &value.to_string());
        let decoded = decode(&fixture);
        assert_eq!(&decoded, expected);
        assert_eq!(serde_json::to_value(&decoded).unwrap(), fixture);
        let payload = fixture.to_string();
        assert_eq!(Receipt::decode(kind, 2, &payload), Receipt::Unavailable);
        assert_eq!(
            Receipt::decode("SessionRename", 1, &payload),
            Receipt::Unavailable
        );
        let mut extra = fixture.clone();
        extra[kind]["revision_extra"] = json!(12);
        assert_eq!(decode(&extra), Receipt::Unavailable);
        if fields.get("approved_device").is_some() {
            let mut nested = fixture.clone();
            nested[kind]["approved_device"]["extra"] = json!(true);
            assert_eq!(decode(&nested), Receipt::Unavailable);
        }
        for path in enum_paths {
            let mut unknown = fixture.clone();
            *unknown[kind].pointer_mut(path).unwrap() = json!("future_variant");
            assert_eq!(decode(&unknown), Receipt::Unavailable, "{kind}{path}");
        }
    }

    #[test]
    fn rxt_003_004_v1_storage_spellings_and_rejection() {
        check(
            "SessionCreate",
            &json!({"session_id":"s","generation":"tg1_00000000000000a1_0000000000000001"}),
            &Receipt::SessionCreate {
                session_id: "s".into(),
                generation: TimelineGeneration::new(0xa1, 1),
            },
            &[],
        );
        check(
            "DeviceApprove",
            &json!({"device_id":"d","role":"client","auth_generation":1}),
            &Receipt::DeviceApprove {
                device_id: "d".into(),
                role: RemotePeerRole::Client,
                auth_generation: 1,
            },
            &["/role"],
        );
        check(
            "Failure",
            &json!({"category":"invalid_request","hint":0,"extension":false}),
            &Receipt::Failure {
                category: ContractErrorCategory::InvalidRequest,
                hint: 0,
                extension: false,
            },
            &["/category"],
        );
        check(
            "PairingRequestDecide",
            &json!({"request_id":"r","status":"approved",
            "approved_device":{"device_id":"d","role":"notifier","auth_generation":2}}),
            &Receipt::PairingRequestDecide {
                request_id: "r".into(),
                status: PairingRequestStatusWire::Approved,
                approved_device: Some(ApprovedDevice {
                    device_id: "d".into(),
                    role: RemotePeerRole::Notifier,
                    auth_generation: 2,
                }),
            },
            &["/status", "/approved_device/role"],
        );
        check(
            "ElicitationRespond",
            &json!({"session_id":"s","elicitation_id":"e","status":"submitted"}),
            &Receipt::ElicitationRespond {
                session_id: "s".into(),
                elicitation_id: "e".into(),
                status: ElicitationCardStatus::Submitted,
            },
            &["/status"],
        );
        check(
            "ReadOnlyExtension",
            &json!({"extension_id":"e","version":"1","subscriptions":["turn_completed","turn_failed","approval_pending"],
            "enabled":true,"grants":["turn_completed"],"pending":1,"received":2,"failures":0,"enqueue_errors":0,"revision":3}),
            &Receipt::ReadOnlyExtension {
                extension_id: "e".into(),
                version: "1".into(),
                subscriptions: vec![
                    ExtensionKind::TurnCompleted,
                    ExtensionKind::TurnFailed,
                    ExtensionKind::ApprovalPending,
                ],
                enabled: true,
                grants: vec![ExtensionKind::TurnCompleted],
                pending: 1,
                received: 2,
                failures: 0,
                enqueue_errors: 0,
                revision: Some(3),
            },
            &["/subscriptions/0", "/grants/0"],
        );
    }
}
