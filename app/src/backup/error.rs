//! Semantic errors for consistent backup creation, verification, isolated restore, and activation.
use crate::error::{IdentityError, PlatformError, StorageError};
use thiserror::Error;

/// Errors produced by backup, verification, isolated restore verification, and target activation.
#[derive(Debug, Error)]
pub enum BackupError {
    #[error("backup path is invalid or unsafe: {0}")]
    UnsafePath(String),
    #[error("backup manifest is invalid or incomplete: {0}")]
    InvalidManifest(String),
    #[error("backup component verification failed: {0}")]
    CorruptComponent(String),
    #[error("declared native component is missing or damaged: {0}")]
    NativeComponentFailed(String),
    #[error("native backup quiescence or consistency proof failed: {0}")]
    NativeQuiescenceFailed(String),
    #[error("prohibited exclusion artifact detected in backup: {0}")]
    ProhibitedArtifact(String),
    #[error("isolated restore target violation: {0}")]
    IsolationViolation(String),
    #[error("activation rejected: {0}")]
    ActivationRejected(String),
    #[error("I/O failed while {context}: {source}")]
    Io {
        context: &'static str,
        #[source]
        source: std::io::Error,
    },
    #[error("serialization failed while {context}: {source}")]
    Json {
        context: &'static str,
        #[source]
        source: serde_json::Error,
    },
    #[error(transparent)]
    Storage(#[from] StorageError),
    #[error(transparent)]
    Identity(#[from] IdentityError),
    #[error(transparent)]
    Platform(#[from] PlatformError),
    #[error("backup storage validation failed: {0}")]
    Database(#[from] sqlx::Error),
    #[error("backup IPC snapshot export failed: {0}")]
    Ipc(String),
}
