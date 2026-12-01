//! The three supplemental audit families (`node_management_audit`, `node_approval_audit`, and
//! `node_session_delete_audit` when present) share one caller-owned `BEGIN IMMEDIATE` and joint
//! `AUDIT_LIMIT = 100_000` budget.
#[cfg(all(test, feature = "approval-owner-acceptance-fixtures"))]
use super::approval_owner::{test_control::ApprovalStatement, test_sql};
use crate::domain::management_audit::{AUDIT_LIMIT, AuditStoreError};
use sqlx::SqliteConnection;

pub(super) async fn validate(c: &mut SqliteConnection) -> Result<(), AuditStoreError> {
    super::schema::validate_management_audit(c).await?;
    super::schema::validate_approval_audit(c).await
}

async fn has_delete_audit_table(c: &mut SqliteConnection) -> Result<bool, AuditStoreError> {
    let exists: i64 = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM main.sqlite_schema WHERE type='table' AND name='node_session_delete_audit')",
    )
    .fetch_one(&mut *c)
    .await
    .map_err(|_| AuditStoreError::Sql)?;
    Ok(exists != 0)
}

pub(super) async fn prune_delete_audit(
    c: &mut SqliteConnection,
    now: i64,
) -> Result<u64, AuditStoreError> {
    if !has_delete_audit_table(c).await? {
        return Ok(0);
    }
    let res = sqlx::query(
        "DELETE FROM main.node_session_delete_audit WHERE retention_hold=0 AND retain_until_ms<=?",
    )
    .bind(now)
    .execute(&mut *c)
    .await
    .map_err(|_| AuditStoreError::Sql)?;
    Ok(res.rows_affected())
}

pub(super) async fn prune_approval(
    c: &mut SqliteConnection,
    now: i64,
) -> Result<(), AuditStoreError> {
    #[cfg(all(test, feature = "approval-owner-acceptance-fixtures"))]
    let fault = test_sql::before(c, ApprovalStatement::AuditDeleteApproval)
        .await
        .map_err(|_| AuditStoreError::Sql)?;
    let result = sqlx::query(
        "DELETE FROM main.node_approval_audit WHERE retention_hold=0 AND retain_until_ms<=?",
    )
    .bind(now)
    .execute(&mut *c)
    .await;
    #[cfg(all(test, feature = "approval-owner-acceptance-fixtures"))]
    test_sql::after(c, fault, &result)
        .await
        .map_err(|_| AuditStoreError::Sql)?;
    result.map_err(|_| AuditStoreError::Sql)?;
    Ok(())
}

pub(super) async fn prune_both(c: &mut SqliteConnection, now: i64) -> Result<(), AuditStoreError> {
    #[cfg(all(test, feature = "approval-owner-acceptance-fixtures"))]
    let fault = test_sql::before(c, ApprovalStatement::AuditDeleteQueue)
        .await
        .map_err(|_| AuditStoreError::Sql)?;
    let result = sqlx::query(
        "DELETE FROM main.node_management_audit WHERE retention_hold=0 AND retain_until_ms<=?",
    )
    .bind(now)
    .execute(&mut *c)
    .await;
    #[cfg(all(test, feature = "approval-owner-acceptance-fixtures"))]
    test_sql::after(c, fault, &result)
        .await
        .map_err(|_| AuditStoreError::Sql)?;
    result.map_err(|_| AuditStoreError::Sql)?;
    prune_approval(c, now).await?;
    let _ = prune_delete_audit(c, now).await?;
    Ok(())
}

pub(super) async fn require_room(c: &mut SqliteConnection) -> Result<(), AuditStoreError> {
    #[cfg(all(test, feature = "approval-owner-acceptance-fixtures"))]
    let fault = test_sql::before(c, ApprovalStatement::AuditCountQueue)
        .await
        .map_err(|_| AuditStoreError::Sql)?;
    let result = sqlx::query_scalar("SELECT COUNT(*) FROM main.node_management_audit")
        .fetch_one(&mut *c)
        .await;
    #[cfg(all(test, feature = "approval-owner-acceptance-fixtures"))]
    test_sql::after(c, fault, &result)
        .await
        .map_err(|_| AuditStoreError::Sql)?;
    let queue: i64 = result.map_err(|_| AuditStoreError::Sql)?;
    #[cfg(all(test, feature = "approval-owner-acceptance-fixtures"))]
    let fault = test_sql::before(c, ApprovalStatement::AuditCountApproval)
        .await
        .map_err(|_| AuditStoreError::Sql)?;
    let result = sqlx::query_scalar("SELECT COUNT(*) FROM main.node_approval_audit")
        .fetch_one(&mut *c)
        .await;
    #[cfg(all(test, feature = "approval-owner-acceptance-fixtures"))]
    test_sql::after(c, fault, &result)
        .await
        .map_err(|_| AuditStoreError::Sql)?;
    let approval: i64 = result.map_err(|_| AuditStoreError::Sql)?;
    let delete_count: i64 = if has_delete_audit_table(c).await? {
        sqlx::query_scalar("SELECT COUNT(*) FROM main.node_session_delete_audit")
            .fetch_one(&mut *c)
            .await
            .map_err(|_| AuditStoreError::Sql)?
    } else {
        0
    };
    let total = queue
        .checked_add(approval)
        .and_then(|v| v.checked_add(delete_count))
        .ok_or(AuditStoreError::Full)?;
    if total >= AUDIT_LIMIT {
        return Err(AuditStoreError::Full);
    }
    Ok(())
}
