//! Consistent backup creation, verification, isolated restore verification, and target activation.
pub mod activate;
pub mod error;
pub mod model;
pub mod native;
pub mod restore;
pub mod snapshot;
pub mod verify;

#[cfg(test)]
mod tests;

pub use activate::activate_restored_target;
pub use error::BackupError;
pub use model::{
    BackupManifest, BackupVerificationReport, CompletionState, ComponentVerifyStatus,
    NativeBackupSpec, NativeComponentManifest, NativeFileManifestEntry, NativeScopeManifestEntry,
    NativeScopeSpec, PlatformConfigSnapshot, RecoveryPromise, RestoreActivationReport,
    RestoreOverallStatus, RestoreVerificationReport,
};
pub use restore::verify_restore;
pub use snapshot::{OnlineSnapshotFn, create_backup};
pub use verify::verify_backup_dir;
