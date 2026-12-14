//! Only legacy conversion knows how to extract historical response fields.
use super::Receipt;
use auriga_protocol::{
    ElicitationCardStatus, ExtensionKind, PairingRequestStatusWire, RemotePeerRole,
    TimelineGeneration,
};
use rusqlite::{Connection, params};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LegacyDevice {
    device_id: String,
    role: RemotePeerRole,
    auth_generation: u64,
}

#[derive(Deserialize)]
#[serde(
    tag = "action",
    content = "data",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
enum LegacyResponse {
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
        approved_device: Option<LegacyDevice>,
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
    },
}

#[derive(Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum LegacyOutcome {
    Ok {
        response: LegacyResponse,
    },
    Err {
        category: auriga_protocol::ContractErrorCategory,
        message: String,
    },
}

#[expect(
    clippy::too_many_lines,
    reason = "逐项列出 v7 可迁移操作及字段，避免完整响应兜底"
)]
fn convert(raw: &str) -> Option<Receipt> {
    let outcome: LegacyOutcome = serde_json::from_str(raw).ok()?;
    let value = match outcome {
        LegacyOutcome::Err { category, message } => {
            if category == auriga_protocol::ContractErrorCategory::Unknown || message.is_empty() {
                return None;
            }
            Receipt::Unavailable
        }
        LegacyOutcome::Ok { response } => match response {
            LegacyResponse::SessionCreate {
                session_id,
                generation,
            } => Receipt::SessionCreate {
                session_id,
                generation,
            },
            LegacyResponse::SessionRename { session_id } => Receipt::SessionRename { session_id },
            LegacyResponse::SessionConfigUpdate { session_id } => {
                Receipt::SessionConfigUpdate { session_id }
            }
            LegacyResponse::SessionPrompt { session_id, run_id } => {
                Receipt::SessionPrompt { session_id, run_id }
            }
            LegacyResponse::SessionCancel { accepted } => Receipt::SessionCancel { accepted },
            LegacyResponse::SessionSteer {
                session_id,
                run_id,
                turn_id,
            } => Receipt::SessionSteer {
                session_id,
                run_id,
                turn_id,
            },
            LegacyResponse::SessionFork {
                source_session_id,
                forked_session_id,
                generation,
            } => Receipt::SessionFork {
                source_session_id,
                forked_session_id,
                generation,
            },
            LegacyResponse::SessionRevert {
                session_id,
                generation,
                reverted_to_turn_index,
                filesystem_unchanged,
            } => Receipt::SessionRevert {
                session_id,
                generation,
                reverted_to_turn_index,
                filesystem_unchanged,
            },
            LegacyResponse::SessionReview {
                session_id,
                run_id,
                generation,
            } => Receipt::SessionReview {
                session_id,
                run_id,
                generation,
            },
            LegacyResponse::SessionArchive {
                session_id,
                archived,
            } => Receipt::SessionArchive {
                session_id,
                archived,
            },
            LegacyResponse::SessionDeleteHard {
                session_id,
                deleted,
                native_delete_attempted,
                native_delete_succeeded,
            } => Receipt::SessionDeleteHard {
                session_id,
                deleted,
                native_delete_attempted,
                native_delete_succeeded,
            },
            LegacyResponse::ExternalSessionPrompt {
                session_id,
                generation,
                run_id,
                newly_registered,
            } => Receipt::ExternalSessionPrompt {
                session_id,
                generation,
                run_id,
                newly_registered,
            },
            LegacyResponse::ApprovalDecide {
                session_id,
                approval_id,
                applied,
            } => Receipt::ApprovalDecide {
                session_id,
                approval_id,
                applied,
            },
            LegacyResponse::ElicitationRespond {
                session_id,
                elicitation_id,
                status,
            } => Receipt::ElicitationRespond {
                session_id,
                elicitation_id,
                status,
            },
            LegacyResponse::DeviceApprove {
                device_id,
                role,
                auth_generation,
            } => Receipt::DeviceApprove {
                device_id,
                role,
                auth_generation,
            },
            LegacyResponse::DeviceRevoke {
                device_id,
                revoked,
                auth_generation,
            } => Receipt::DeviceRevoke {
                device_id,
                revoked,
                auth_generation,
            },
            LegacyResponse::PairingRequestDecide {
                request_id,
                status,
                approved_device,
            } => Receipt::PairingRequestDecide {
                request_id,
                status,
                approved_device: approved_device.map(|d| super::ApprovedDevice {
                    device_id: d.device_id,
                    role: d.role,
                    auth_generation: d.auth_generation,
                }),
            },
            LegacyResponse::PushTargetRegister {
                push_target_id,
                notifier_device_id,
                updated_at_ms,
            } => Receipt::PushTargetRegister {
                push_target_id,
                notifier_device_id,
                updated_at_ms,
            },
            LegacyResponse::PushTargetUnregister {
                removed,
                push_target_id,
            } => Receipt::PushTargetUnregister {
                removed,
                push_target_id,
            },
            LegacyResponse::ReadOnlyExtension {
                extension_id,
                version,
                subscriptions,
                enabled,
                grants,
                pending,
                received,
                failures,
                enqueue_errors,
            } => Receipt::ReadOnlyExtension {
                extension_id,
                version,
                subscriptions,
                enabled,
                grants,
                pending,
                received,
                failures,
                enqueue_errors,
                revision: None,
            },
        },
    };
    value.valid().then_some(value)
}

pub(super) const SCHEMA: &str = "
 CREATE TABLE command_idempotency (
    client_id TEXT NOT NULL,
    request_id TEXT NOT NULL,
    fingerprint TEXT NOT NULL,
    kind TEXT NOT NULL,
    receipt_version INTEGER NOT NULL,
    payload TEXT NOT NULL,
    created_at_ms INTEGER NOT NULL,
    PRIMARY KEY(client_id, request_id)
 );
 CREATE INDEX idx_command_idempotency_client_time ON command_idempotency(client_id,created_at_ms DESC);
 CREATE INDEX idx_receipt_age ON command_idempotency(created_at_ms);";

pub(super) fn migrate(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "ALTER TABLE command_idempotency RENAME TO legacy_receipts;
 DROP INDEX IF EXISTS idx_command_idempotency_client_time;",
    )?;
    conn.execute_batch(SCHEMA)?;
    {
        let mut stmt = conn.prepare(
            "SELECT client_id, request_id, fingerprint, outcome_json, created_at_ms
             FROM legacy_receipts",
        )?;
        let mut rows = stmt.query([])?;
        let mut insert =
            conn.prepare("INSERT INTO command_idempotency VALUES(?1,?2,?3,?4,1,?5,?6)")?;
        while let Some(row) = rows.next()? {
            let id: String = row.get(0)?;
            let mut receipt =
                convert(&row.get::<_, String>(3)?).ok_or(rusqlite::Error::InvalidQuery)?;
            if !matches!(id.as_str(), "local:owner" | "local:admin") {
                receipt = Receipt::Unavailable;
            }
            let payload =
                serde_json::to_string(&receipt).map_err(|_| rusqlite::Error::InvalidQuery)?;
            insert.execute(params![
                id,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                receipt.kind(),
                payload,
                row.get::<_, i64>(4)?
            ])?;
        }
    }
    conn.execute_batch("DROP TABLE legacy_receipts;")
}
