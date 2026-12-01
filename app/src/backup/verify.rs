//! Backup manifest validation, prohibited artifact scanning, and digest verification.
use std::{collections::HashSet, fs, path::Path};

use crate::storage::SCHEMA_VERSION;

use super::{
    error::BackupError,
    model::{
        BackupManifest, BackupVerificationReport, CompletionState, ComponentVerifyStatus,
        FIXED_EXCLUSIONS, MANIFEST_VERSION, NativeComponentManifest, PlatformConfigSnapshot,
    },
    snapshot::{
        check_no_reparse_ancestors, ensure_safe_relative_path, is_reparse_or_symlink, sha256_file,
        validate_control_plane_sqlite,
    },
};

const PROHIBITED_ROOT_ENTRIES: [&str; 6] = [
    "identity.key",
    ".node.lock",
    "transcript-cache.sqlite3",
    "transcript-cache.sqlite3-wal",
    "transcript-cache.sqlite3-shm",
    "transcript-cache.sqlite3-journal",
];

pub(crate) fn scan_no_prohibited_artifacts(backup_dir: &Path) -> Result<(), BackupError> {
    scan_dir_recursive(backup_dir, backup_dir)
}

fn scan_dir_recursive(base: &Path, current: &Path) -> Result<(), BackupError> {
    let entries = fs::read_dir(current).map_err(|source| BackupError::Io {
        context: "scanning backup directory for prohibited artifacts",
        source,
    })?;
    for entry in entries {
        let entry = entry.map_err(|source| BackupError::Io {
            context: "reading backup directory entry",
            source,
        })?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path).map_err(|source| BackupError::Io {
            context: "inspecting backup entry",
            source,
        })?;
        if is_reparse_or_symlink(&meta) {
            return Err(BackupError::UnsafePath(format!(
                "symlink or reparse point forbidden inside backup: {}",
                path.display()
            )));
        }
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if PROHIBITED_ROOT_ENTRIES.iter().any(|p| *p == name)
            || name.starts_with("transcript-cache")
        {
            let rel = path.strip_prefix(base).unwrap_or(&path);
            return Err(BackupError::ProhibitedArtifact(format!(
                "prohibited excluded artifact present at {}",
                rel.display()
            )));
        }
        if meta.is_dir() {
            scan_dir_recursive(base, &path)?;
        }
    }
    Ok(())
}

pub(crate) fn read_and_validate_manifest_header(
    backup_dir: &Path,
) -> Result<BackupManifest, BackupError> {
    check_no_reparse_ancestors(backup_dir)?;
    let manifest_path = backup_dir.join("manifest.json");
    let meta = fs::symlink_metadata(&manifest_path).map_err(|source| {
        if source.kind() == std::io::ErrorKind::NotFound {
            BackupError::InvalidManifest("manifest.json is missing".to_owned())
        } else {
            BackupError::Io {
                context: "inspecting manifest.json",
                source,
            }
        }
    })?;
    if is_reparse_or_symlink(&meta) || !meta.is_file() {
        return Err(BackupError::UnsafePath(
            "manifest.json must be a regular file".to_owned(),
        ));
    }
    let raw = fs::read(&manifest_path).map_err(|source| BackupError::Io {
        context: "reading manifest.json",
        source,
    })?;
    let manifest: BackupManifest = serde_json::from_slice(&raw)
        .map_err(|e| BackupError::InvalidManifest(format!("malformed manifest.json: {e}")))?;

    if manifest.manifest_version != MANIFEST_VERSION {
        return Err(BackupError::InvalidManifest(format!(
            "unsupported manifest_version {}",
            manifest.manifest_version
        )));
    }
    if manifest.source_node.control_plane_schema_version != SCHEMA_VERSION {
        return Err(BackupError::InvalidManifest(format!(
            "unsupported control_plane_schema_version {} (expected {SCHEMA_VERSION})",
            manifest.source_node.control_plane_schema_version
        )));
    }
    if manifest.completion_state != CompletionState::Complete {
        return Err(BackupError::InvalidManifest(format!(
            "backup is not complete (completion_state={:?})",
            manifest.completion_state
        )));
    }
    if !manifest.recovery_promise.transcript_cache_excluded
        || !manifest.recovery_promise.ephemeral_control_state_excluded
        || !manifest.recovery_promise.identity_private_key_excluded
    {
        return Err(BackupError::ProhibitedArtifact(
            "manifest recovery_promise violates required exclusion flags".to_owned(),
        ));
    }
    for required_exclusion in FIXED_EXCLUSIONS {
        if !manifest
            .exclusions
            .iter()
            .any(|item| item == required_exclusion)
        {
            return Err(BackupError::InvalidManifest(format!(
                "manifest exclusions missing required item '{required_exclusion}'"
            )));
        }
    }
    if !manifest.recovery_promise.platform_management_included {
        return Err(BackupError::InvalidManifest(
            "platform_management_included must be true".to_owned(),
        ));
    }
    scan_no_prohibited_artifacts(backup_dir)?;
    Ok(manifest)
}

pub(crate) fn verify_platform_config(
    backup_dir: &Path,
    manifest: &BackupManifest,
) -> Result<ComponentVerifyStatus, BackupError> {
    let cfg_rel = ensure_safe_relative_path(&manifest.components.platform_config.relative_path)?;
    let cfg_path = backup_dir.join(cfg_rel);
    let (cfg_sha, cfg_len) = sha256_file(&cfg_path)
        .map_err(|e| BackupError::CorruptComponent(format!("platform_config unreadable: {e}")))?;
    if cfg_sha != manifest.components.platform_config.sha256
        || cfg_len != manifest.components.platform_config.size_bytes
    {
        return Err(BackupError::CorruptComponent(
            "platform_config digest or size mismatch".to_owned(),
        ));
    }
    let cfg_bytes = fs::read(&cfg_path).map_err(|source| BackupError::Io {
        context: "reading platform config snapshot",
        source,
    })?;
    let cfg_snapshot: PlatformConfigSnapshot = serde_json::from_slice(&cfg_bytes)
        .map_err(|e| BackupError::CorruptComponent(format!("invalid platform_config JSON: {e}")))?;
    if !cfg_snapshot.tls_key_excluded {
        return Err(BackupError::ProhibitedArtifact(
            "platform_config does not attest tls_key_excluded=true".to_owned(),
        ));
    }
    Ok(ComponentVerifyStatus::Verified)
}

pub(crate) async fn verify_platform_management(
    backup_dir: &Path,
    manifest: &BackupManifest,
) -> Result<ComponentVerifyStatus, BackupError> {
    let db_rel = ensure_safe_relative_path(&manifest.components.platform_management.relative_path)?;
    let db_path = backup_dir.join(db_rel);
    let (db_sha, db_len) = sha256_file(&db_path).map_err(|e| {
        BackupError::CorruptComponent(format!("platform_management SQLite unreadable: {e}"))
    })?;
    if db_sha != manifest.components.platform_management.sha256
        || db_len != manifest.components.platform_management.size_bytes
    {
        return Err(BackupError::CorruptComponent(
            "platform_management SQLite digest or size mismatch".to_owned(),
        ));
    }
    let actual_node_id = validate_control_plane_sqlite(&db_path).await?;
    if actual_node_id != manifest.source_node.node_id {
        return Err(BackupError::CorruptComponent(
            "platform_management node_meta.node_id does not match manifest.source_node.node_id"
                .to_owned(),
        ));
    }

    Ok(ComponentVerifyStatus::Verified)
}

pub(crate) fn verify_native_components(
    backup_dir: &Path,
    manifest: &BackupManifest,
) -> Result<ComponentVerifyStatus, BackupError> {
    match &manifest.components.native {
        NativeComponentManifest::NotIncluded { scopes, .. } => {
            if !scopes.is_empty() || manifest.recovery_promise.native_sessions_included {
                return Err(BackupError::InvalidManifest(
                    "native status is not_included while scopes or recovery_promise claim native data"
                        .to_owned(),
                ));
            }
            Ok(ComponentVerifyStatus::NotIncluded)
        }
        NativeComponentManifest::Included { scopes, .. } => {
            if !manifest.recovery_promise.native_sessions_included {
                return Err(BackupError::InvalidManifest(
                    "native status is included while recovery_promise.native_sessions_included is false"
                        .to_owned(),
                ));
            }
            if scopes.is_empty() {
                return Err(BackupError::NativeComponentFailed(
                    "manifest declares native included but scope list is empty".to_owned(),
                ));
            }
            let mut seen_scopes = HashSet::with_capacity(scopes.len());
            for scope in scopes {
                super::native::validate_scope_id(&scope.scope_id)?;
                if !seen_scopes.insert(scope.scope_id.as_str()) {
                    return Err(BackupError::InvalidManifest(format!(
                        "duplicate native scope_id '{}' in manifest",
                        scope.scope_id
                    )));
                }
                let rel_root = ensure_safe_relative_path(&scope.relative_root)?;
                let scope_dir = backup_dir.join(&rel_root);
                let meta = fs::symlink_metadata(&scope_dir).map_err(|source| {
                    BackupError::NativeComponentFailed(format!(
                        "declared native scope '{}' directory missing: {source}",
                        scope.scope_id
                    ))
                })?;
                if is_reparse_or_symlink(&meta) || !meta.is_dir() {
                    return Err(BackupError::NativeComponentFailed(format!(
                        "declared native scope '{}' is not a regular directory",
                        scope.scope_id
                    )));
                }
                if scope.files.is_empty() {
                    return Err(BackupError::NativeComponentFailed(format!(
                        "declared native scope '{}' lists zero files",
                        scope.scope_id
                    )));
                }
                for entry in &scope.files {
                    let file_rel = ensure_safe_relative_path(&entry.relative_path)?;
                    if !file_rel.starts_with(&rel_root) {
                        return Err(BackupError::UnsafePath(format!(
                            "native file {} escapes scope root {}",
                            entry.relative_path, scope.relative_root
                        )));
                    }
                    let file_path = backup_dir.join(&file_rel);
                    let (actual_sha, actual_len) = sha256_file(&file_path).map_err(|e| {
                        BackupError::NativeComponentFailed(format!(
                            "declared native file '{}' missing or unreadable: {e}",
                            entry.relative_path
                        ))
                    })?;
                    if actual_sha != entry.sha256 || actual_len != entry.size_bytes {
                        return Err(BackupError::NativeComponentFailed(format!(
                            "declared native file '{}' digest or size mismatch",
                            entry.relative_path
                        )));
                    }
                }
            }
            Ok(ComponentVerifyStatus::Verified)
        }
    }
}

/// Verifies a backup directory against its `manifest.json` without mutating any data.
///
/// # Errors
///
/// Returns `BackupError` only on unreadable directory or filesystem failures outside structured
/// manifest/component verification; component corruption is captured in `BackupVerificationReport`.
pub async fn verify_backup_dir(backup_dir: &Path) -> Result<BackupVerificationReport, BackupError> {
    let manifest = match read_and_validate_manifest_header(backup_dir) {
        Ok(m) => m,
        Err(err) => {
            return Ok(BackupVerificationReport {
                backup_id: String::new(),
                backup_dir: backup_dir.display().to_string(),
                completion_state: CompletionState::Failed,
                source_node_id: String::new(),
                schema_version: 0,
                platform_config: ComponentVerifyStatus::Failed,
                platform_management: ComponentVerifyStatus::Failed,
                native: ComponentVerifyStatus::Failed,
                valid: false,
                restores_chat_history_or_model_context: false,
                failure_reason: Some(err.to_string()),
            });
        }
    };

    let mut errors = Vec::new();
    let cfg_status = match verify_platform_config(backup_dir, &manifest) {
        Ok(status) => status,
        Err(err) => {
            errors.push(err.to_string());
            ComponentVerifyStatus::Failed
        }
    };
    let mgmt_status = match verify_platform_management(backup_dir, &manifest).await {
        Ok(status) => status,
        Err(err) => {
            errors.push(err.to_string());
            ComponentVerifyStatus::Failed
        }
    };
    let native_status = match verify_native_components(backup_dir, &manifest) {
        Ok(status) => status,
        Err(err) => {
            errors.push(err.to_string());
            ComponentVerifyStatus::Failed
        }
    };

    let valid = errors.is_empty();
    let failure_reason = if errors.is_empty() {
        None
    } else {
        Some(errors.join("; "))
    };

    Ok(BackupVerificationReport {
        backup_id: manifest.backup_id,
        backup_dir: backup_dir.display().to_string(),
        completion_state: manifest.completion_state,
        source_node_id: manifest.source_node.node_id,
        schema_version: manifest.source_node.control_plane_schema_version,
        platform_config: cfg_status,
        platform_management: mgmt_status,
        native: native_status,
        valid,
        restores_chat_history_or_model_context: valid
            && matches!(native_status, ComponentVerifyStatus::Verified),
        failure_reason,
    })
}
