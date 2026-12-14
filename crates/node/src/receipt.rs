//! 明确列举允许持久化的字段，协议增加字段时重新审查。
use super::{db, port};
use auriga_protocol as wire;

#[expect(
    clippy::too_many_lines,
    reason = "穷尽双向映射，新增结果字段须显式审查"
)]
pub(super) fn to_db(value: port::Receipt) -> db::Receipt {
    match value {
        port::Receipt::SessionCreate(wire::SessionCreatedResult {
            session_id,
            generation,
        }) => db::Receipt::SessionCreate {
            session_id,
            generation,
        },
        port::Receipt::SessionRename(wire::SessionMutationAck { session_id }) => {
            db::Receipt::SessionRename { session_id }
        }
        port::Receipt::SessionConfigUpdate(wire::SessionMutationAck { session_id }) => {
            db::Receipt::SessionConfigUpdate { session_id }
        }
        port::Receipt::SessionPrompt(wire::SessionPromptAcceptedResult { session_id, run_id }) => {
            db::Receipt::SessionPrompt { session_id, run_id }
        }
        port::Receipt::SessionCancel(wire::EmptyCommandAck { accepted }) => {
            db::Receipt::SessionCancel { accepted }
        }
        port::Receipt::SessionSteer(wire::SessionSteeredResult {
            session_id,
            run_id,
            turn_id,
        }) => db::Receipt::SessionSteer {
            session_id,
            run_id,
            turn_id,
        },
        port::Receipt::SessionFork(wire::SessionForkedResult {
            source_session_id,
            forked_session_id,
            generation,
        }) => db::Receipt::SessionFork {
            source_session_id,
            forked_session_id,
            generation,
        },
        port::Receipt::SessionRevert(wire::SessionRevertedResult {
            session_id,
            generation,
            reverted_to_turn_index,
            filesystem_unchanged,
        }) => db::Receipt::SessionRevert {
            session_id,
            generation,
            reverted_to_turn_index,
            filesystem_unchanged,
        },
        port::Receipt::SessionReview(wire::SessionReviewStartedResult {
            session_id,
            run_id,
            generation,
        }) => db::Receipt::SessionReview {
            session_id,
            run_id,
            generation,
        },
        port::Receipt::SessionArchive(wire::SessionArchivedResult {
            session_id,
            archived,
        }) => db::Receipt::SessionArchive {
            session_id,
            archived,
        },
        port::Receipt::SessionDeleteHard(wire::SessionDeletedResult {
            session_id,
            deleted,
            native_delete_attempted,
            native_delete_succeeded,
        }) => db::Receipt::SessionDeleteHard {
            session_id,
            deleted,
            native_delete_attempted,
            native_delete_succeeded,
        },
        port::Receipt::ExternalSessionPrompt(wire::ExternalSessionPromptResult {
            session_id,
            generation,
            run_id,
            newly_registered,
        }) => db::Receipt::ExternalSessionPrompt {
            session_id,
            generation,
            run_id,
            newly_registered,
        },
        port::Receipt::ApprovalDecide(wire::ApprovalDecidedResult {
            session_id,
            approval_id,
            applied,
        }) => db::Receipt::ApprovalDecide {
            session_id,
            approval_id,
            applied,
        },
        port::Receipt::ElicitationRespond(wire::ElicitationRespondedResult {
            session_id,
            elicitation_id,
            status,
        }) => db::Receipt::ElicitationRespond {
            session_id,
            elicitation_id,
            status,
        },
        port::Receipt::DeviceApprove(wire::DeviceApprovedResult {
            device_id,
            role,
            auth_generation,
        }) => db::Receipt::DeviceApprove {
            device_id,
            role,
            auth_generation,
        },
        port::Receipt::DeviceRevoke(wire::DeviceRevokeResult {
            device_id,
            revoked,
            auth_generation,
        }) => db::Receipt::DeviceRevoke {
            device_id,
            revoked,
            auth_generation,
        },
        port::Receipt::PairingRequestDecide(wire::PairingRequestDecidedResult {
            request_id,
            status,
            approved_device,
        }) => db::Receipt::PairingRequestDecide {
            request_id,
            status,
            approved_device: approved_device.map(
                |wire::DeviceApprovedResult {
                     device_id,
                     role,
                     auth_generation,
                 }| db::ApprovedDevice {
                    device_id,
                    role,
                    auth_generation,
                },
            ),
        },
        port::Receipt::PushTargetRegister(wire::PushTargetRegisteredResult {
            push_target_id,
            notifier_device_id,
            updated_at_ms,
        }) => db::Receipt::PushTargetRegister {
            push_target_id,
            notifier_device_id,
            updated_at_ms,
        },
        port::Receipt::PushTargetUnregister(wire::PushTargetUnregisteredResult {
            removed,
            push_target_id,
        }) => db::Receipt::PushTargetUnregister {
            removed,
            push_target_id,
        },
        port::Receipt::ReadOnlyExtension(
            wire::ExtensionStatus {
                extension_id,
                version,
                subscriptions,
                enabled,
                grants,
                pending,
                received,
                failures,
                enqueue_errors,
            },
            revision,
        ) => db::Receipt::ReadOnlyExtension {
            extension_id,
            version,
            subscriptions,
            enabled,
            grants,
            pending,
            received,
            failures,
            enqueue_errors,
            revision,
        },
        port::Receipt::Failure {
            category,
            hint,
            extension,
        } => db::Receipt::Failure {
            category,
            hint,
            extension,
        },
        port::Receipt::Unavailable => db::Receipt::Unavailable,
    }
}
#[expect(
    clippy::too_many_lines,
    reason = "穷尽双向映射，新增结果字段须显式审查"
)]
pub(super) fn from_db(value: db::Receipt) -> port::Receipt {
    match value {
        db::Receipt::SessionCreate {
            session_id,
            generation,
        } => port::Receipt::SessionCreate(wire::SessionCreatedResult {
            session_id,
            generation,
        }),
        db::Receipt::SessionRename { session_id } => {
            port::Receipt::SessionRename(wire::SessionMutationAck { session_id })
        }
        db::Receipt::SessionConfigUpdate { session_id } => {
            port::Receipt::SessionConfigUpdate(wire::SessionMutationAck { session_id })
        }
        db::Receipt::SessionPrompt { session_id, run_id } => {
            port::Receipt::SessionPrompt(wire::SessionPromptAcceptedResult { session_id, run_id })
        }
        db::Receipt::SessionCancel { accepted } => {
            port::Receipt::SessionCancel(wire::EmptyCommandAck { accepted })
        }
        db::Receipt::SessionSteer {
            session_id,
            run_id,
            turn_id,
        } => port::Receipt::SessionSteer(wire::SessionSteeredResult {
            session_id,
            run_id,
            turn_id,
        }),
        db::Receipt::SessionFork {
            source_session_id,
            forked_session_id,
            generation,
        } => port::Receipt::SessionFork(wire::SessionForkedResult {
            source_session_id,
            forked_session_id,
            generation,
        }),
        db::Receipt::SessionRevert {
            session_id,
            generation,
            reverted_to_turn_index,
            filesystem_unchanged,
        } => port::Receipt::SessionRevert(wire::SessionRevertedResult {
            session_id,
            generation,
            reverted_to_turn_index,
            filesystem_unchanged,
        }),
        db::Receipt::SessionReview {
            session_id,
            run_id,
            generation,
        } => port::Receipt::SessionReview(wire::SessionReviewStartedResult {
            session_id,
            run_id,
            generation,
        }),
        db::Receipt::SessionArchive {
            session_id,
            archived,
        } => port::Receipt::SessionArchive(wire::SessionArchivedResult {
            session_id,
            archived,
        }),
        db::Receipt::SessionDeleteHard {
            session_id,
            deleted,
            native_delete_attempted,
            native_delete_succeeded,
        } => port::Receipt::SessionDeleteHard(wire::SessionDeletedResult {
            session_id,
            deleted,
            native_delete_attempted,
            native_delete_succeeded,
        }),
        db::Receipt::ExternalSessionPrompt {
            session_id,
            generation,
            run_id,
            newly_registered,
        } => port::Receipt::ExternalSessionPrompt(wire::ExternalSessionPromptResult {
            session_id,
            generation,
            run_id,
            newly_registered,
        }),
        db::Receipt::ApprovalDecide {
            session_id,
            approval_id,
            applied,
        } => port::Receipt::ApprovalDecide(wire::ApprovalDecidedResult {
            session_id,
            approval_id,
            applied,
        }),
        db::Receipt::ElicitationRespond {
            session_id,
            elicitation_id,
            status,
        } => port::Receipt::ElicitationRespond(wire::ElicitationRespondedResult {
            session_id,
            elicitation_id,
            status,
        }),
        db::Receipt::DeviceApprove {
            device_id,
            role,
            auth_generation,
        } => port::Receipt::DeviceApprove(wire::DeviceApprovedResult {
            device_id,
            role,
            auth_generation,
        }),
        db::Receipt::DeviceRevoke {
            device_id,
            revoked,
            auth_generation,
        } => port::Receipt::DeviceRevoke(wire::DeviceRevokeResult {
            device_id,
            revoked,
            auth_generation,
        }),
        db::Receipt::PairingRequestDecide {
            request_id,
            status,
            approved_device,
        } => port::Receipt::PairingRequestDecide(wire::PairingRequestDecidedResult {
            request_id,
            status,
            approved_device: approved_device.map(
                |db::ApprovedDevice {
                     device_id,
                     role,
                     auth_generation,
                 }| wire::DeviceApprovedResult {
                    device_id,
                    role,
                    auth_generation,
                },
            ),
        }),
        db::Receipt::PushTargetRegister {
            push_target_id,
            notifier_device_id,
            updated_at_ms,
        } => port::Receipt::PushTargetRegister(wire::PushTargetRegisteredResult {
            push_target_id,
            notifier_device_id,
            updated_at_ms,
        }),
        db::Receipt::PushTargetUnregister {
            removed,
            push_target_id,
        } => port::Receipt::PushTargetUnregister(wire::PushTargetUnregisteredResult {
            removed,
            push_target_id,
        }),
        db::Receipt::ReadOnlyExtension {
            extension_id,
            version,
            subscriptions,
            enabled,
            grants,
            pending,
            received,
            failures,
            enqueue_errors,
            revision,
        } => port::Receipt::ReadOnlyExtension(
            wire::ExtensionStatus {
                extension_id,
                version,
                subscriptions,
                enabled,
                grants,
                pending,
                received,
                failures,
                enqueue_errors,
            },
            revision,
        ),
        db::Receipt::Failure {
            category,
            hint,
            extension,
        } => port::Receipt::Failure {
            category,
            hint,
            extension,
        },
        db::Receipt::Unavailable => port::Receipt::Unavailable,
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[allow(
        clippy::too_many_lines,
        reason = "每种持久操作独立构造输入，固化允许字段"
    )]
    fn cstr_011_all_receipts_round_trip_without_a_wire_envelope() {
        let cases = [
            port::Receipt::SessionCreate(wire::SessionCreatedResult {
                session_id: "session_id".into(),
                generation: wire::TimelineGeneration::new(9, 1),
            }),
            port::Receipt::SessionRename(wire::SessionMutationAck {
                session_id: "session_id".into(),
            }),
            port::Receipt::SessionConfigUpdate(wire::SessionMutationAck {
                session_id: "session_id".into(),
            }),
            port::Receipt::SessionPrompt(wire::SessionPromptAcceptedResult {
                session_id: "session_id".into(),
                run_id: "run_id".into(),
            }),
            port::Receipt::SessionCancel(wire::EmptyCommandAck { accepted: true }),
            port::Receipt::SessionSteer(wire::SessionSteeredResult {
                session_id: "session_id".into(),
                run_id: "run_id".into(),
                turn_id: "turn_id".into(),
            }),
            port::Receipt::SessionFork(wire::SessionForkedResult {
                source_session_id: "source_session_id".into(),
                forked_session_id: "forked_session_id".into(),
                generation: wire::TimelineGeneration::new(9, 1),
            }),
            port::Receipt::SessionRevert(wire::SessionRevertedResult {
                session_id: "session_id".into(),
                generation: wire::TimelineGeneration::new(9, 1),
                reverted_to_turn_index: 1,
                filesystem_unchanged: true,
            }),
            port::Receipt::SessionReview(wire::SessionReviewStartedResult {
                session_id: "session_id".into(),
                run_id: "run_id".into(),
                generation: wire::TimelineGeneration::new(9, 1),
            }),
            port::Receipt::SessionArchive(wire::SessionArchivedResult {
                session_id: "session_id".into(),
                archived: true,
            }),
            port::Receipt::SessionDeleteHard(wire::SessionDeletedResult {
                session_id: "session_id".into(),
                deleted: true,
                native_delete_attempted: true,
                native_delete_succeeded: true,
            }),
            port::Receipt::ExternalSessionPrompt(wire::ExternalSessionPromptResult {
                session_id: "session_id".into(),
                generation: wire::TimelineGeneration::new(9, 1),
                run_id: Some("id".into()),
                newly_registered: true,
            }),
            port::Receipt::ApprovalDecide(wire::ApprovalDecidedResult {
                session_id: "session_id".into(),
                approval_id: "approval_id".into(),
                applied: true,
            }),
            port::Receipt::ElicitationRespond(wire::ElicitationRespondedResult {
                session_id: "session_id".into(),
                elicitation_id: "elicitation_id".into(),
                status: wire::ElicitationCardStatus::Submitted,
            }),
            port::Receipt::DeviceApprove(wire::DeviceApprovedResult {
                device_id: "device_id".into(),
                role: wire::RemotePeerRole::Notifier,
                auth_generation: 3,
            }),
            port::Receipt::DeviceRevoke(wire::DeviceRevokeResult {
                device_id: "device_id".into(),
                revoked: true,
                auth_generation: Some(3),
            }),
            port::Receipt::PairingRequestDecide(wire::PairingRequestDecidedResult {
                request_id: "request_id".into(),
                status: wire::PairingRequestStatusWire::Approved,
                approved_device: Some(wire::DeviceApprovedResult {
                    device_id: "d".into(),
                    auth_generation: 3,
                    role: wire::RemotePeerRole::Client,
                }),
            }),
            port::Receipt::PushTargetRegister(wire::PushTargetRegisteredResult {
                push_target_id: "push_target_id".into(),
                notifier_device_id: "notifier_device_id".into(),
                updated_at_ms: 42,
            }),
            port::Receipt::PushTargetUnregister(wire::PushTargetUnregisteredResult {
                removed: true,
                push_target_id: Some("id".into()),
            }),
            port::Receipt::ReadOnlyExtension(
                wire::ExtensionStatus {
                    extension_id: "extension_id".into(),
                    version: "version".into(),
                    subscriptions: vec![wire::ExtensionKind::TurnCompleted],
                    enabled: true,
                    grants: vec![wire::ExtensionKind::TurnCompleted],
                    pending: 1,
                    received: 1,
                    failures: 1,
                    enqueue_errors: 1,
                },
                Some(3),
            ),
            port::Receipt::Failure {
                category: wire::ContractErrorCategory::InvalidRequest,
                hint: 1,
                extension: false,
            },
            port::Receipt::Unavailable,
        ];
        for expected in cases {
            let db_value = to_db(expected.clone());
            let encoded = serde_json::to_string(&db_value).unwrap();
            for forbidden in [
                "response",
                "action",
                "workspacePath",
                "capabilities",
                "idleWarning",
                "message",
                "publicKeyFingerprint",
            ] {
                assert!(!encoded.contains(forbidden));
            }
            assert_eq!(from_db(serde_json::from_str(&encoded).unwrap()), expected);
        }
    }
}
