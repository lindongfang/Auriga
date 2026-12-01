//! Isolated restore verification strictly honoring manifest component declarations (SR-005).
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

use crate::platform::{protect_private_directory, protect_private_file};

use super::{
    error::BackupError,
    model::{
        ComponentVerifyStatus, NativeComponentManifest, RestoreOverallStatus,
        RestoreVerificationReport,
    },
    snapshot::{
        check_no_reparse_ancestors, copy_regular_file_verified, ensure_safe_relative_path,
        is_reparse_or_symlink, prepare_empty_target_dir, sha256_file,
        validate_control_plane_sqlite, write_json_atomic,
    },
    verify::{
        read_and_validate_manifest_header, verify_native_components, verify_platform_config,
        verify_platform_management,
    },
};

/// Verifies a backup package and restores it into an isolated empty `target_dir`.
///
/// Never creates `identity.key`, touches live databases, or accesses native storage outside
/// the backup package.
///
/// # Errors
///
/// Returns `BackupError` if `target_dir` violates isolation guards, manifest/platform checks fail,
/// or any declared native component is missing or corrupt (without silently downgrading).
pub async fn verify_restore(
    backup_dir: &Path,
    target_dir: &Path,
    protected_dirs: &[&Path],
) -> Result<RestoreVerificationReport, BackupError> {
    check_no_reparse_ancestors(backup_dir)?;
    let canonical_backup = fs::canonicalize(backup_dir).map_err(|source| BackupError::Io {
        context: "canonicalizing backup directory",
        source,
    })?;
    let mut forbidden: Vec<&Path> = Vec::with_capacity(protected_dirs.len() + 1);
    forbidden.push(&canonical_backup);
    forbidden.extend_from_slice(protected_dirs);

    let canonical_target = prepare_empty_target_dir(target_dir, &forbidden)?;
    let manifest = read_and_validate_manifest_header(&canonical_backup)?;

    let (platform_cfg_status, platform_mgmt_status) =
        stage_platform_components_into_target(&canonical_backup, &canonical_target, &manifest)
            .await?;

    let native_result = restore_declared_native(&canonical_backup, &canonical_target, &manifest);
    let (native_status, overall_status, activatable, failure_reason, restores_context, notice) =
        summarize_restore_outcome(&native_result);

    // Never create `identity.key` or `transcript-cache.sqlite3` during isolated restore verification.
    let report = RestoreVerificationReport {
        backup_id: manifest.backup_id,
        backup_dir: canonical_backup.display().to_string(),
        target_dir: canonical_target.display().to_string(),
        source_node_id: manifest.source_node.node_id,
        schema_version: manifest.source_node.control_plane_schema_version,
        platform_config: platform_cfg_status,
        platform_management: platform_mgmt_status,
        native: native_status,
        overall_status,
        activatable,
        restores_chat_history_or_model_context: restores_context,
        session_control_state_reset: true,
        unresolved_native_references_retained_as_metadata: true,
        notice,
        failure_reason,
    };
    let report_path = canonical_target.join("restore-verification.json");
    write_json_atomic(&report_path, &report)?;

    match native_result {
        Ok(ComponentVerifyStatus::Failed) => Err(BackupError::NativeComponentFailed(
            "native component verification failed".to_owned(),
        )),
        Err(err) => Err(err),
        Ok(_) => Ok(report),
    }
}

async fn stage_platform_components_into_target(
    canonical_backup: &Path,
    canonical_target: &Path,
    manifest: &super::model::BackupManifest,
) -> Result<(ComponentVerifyStatus, ComponentVerifyStatus), BackupError> {
    let platform_cfg_status = verify_platform_config(canonical_backup, manifest)?;
    let platform_mgmt_status = verify_platform_management(canonical_backup, manifest).await?;

    let cfg_src = canonical_backup.join(ensure_safe_relative_path(
        &manifest.components.platform_config.relative_path,
    )?);
    let cfg_dst = canonical_target.join("config-snapshot.json");
    let (copied_cfg_sha, copied_cfg_len) = copy_regular_file_verified(&cfg_src, &cfg_dst)?;
    if copied_cfg_sha != manifest.components.platform_config.sha256
        || copied_cfg_len != manifest.components.platform_config.size_bytes
    {
        return Err(BackupError::CorruptComponent(
            "copied platform config snapshot digest mismatch".to_owned(),
        ));
    }

    let db_src = canonical_backup.join(ensure_safe_relative_path(
        &manifest.components.platform_management.relative_path,
    )?);
    let db_dst = canonical_target.join("node.sqlite3");
    let (copied_db_sha, copied_db_len) = copy_regular_file_verified(&db_src, &db_dst)?;
    if copied_db_sha != manifest.components.platform_management.sha256
        || copied_db_len != manifest.components.platform_management.size_bytes
    {
        return Err(BackupError::CorruptComponent(
            "copied platform SQLite digest mismatch".to_owned(),
        ));
    }
    protect_private_file(&db_dst)?;
    let restored_node_id = validate_control_plane_sqlite(&db_dst).await?;
    if restored_node_id != manifest.source_node.node_id {
        return Err(BackupError::CorruptComponent(
            "restored node.sqlite3 node_id mismatch".to_owned(),
        ));
    }
    Ok((platform_cfg_status, platform_mgmt_status))
}

fn summarize_restore_outcome(
    native_result: &Result<ComponentVerifyStatus, BackupError>,
) -> (
    ComponentVerifyStatus,
    RestoreOverallStatus,
    bool,
    Option<String>,
    bool,
    String,
) {
    match native_result {
        Ok(ComponentVerifyStatus::NotIncluded) => (
            ComponentVerifyStatus::NotIncluded,
            RestoreOverallStatus::PlatformOnlyVerified,
            true,
            None,
            false,
            "Platform configuration and control-plane management facts verified into isolated target; native chat history and model context are NOT included or restored. Existing native references remain non-executable historical metadata; explicit activation with a new node identity is required before starting a node."
                .to_owned(),
        ),
        Ok(ComponentVerifyStatus::Verified) => (
            ComponentVerifyStatus::Verified,
            RestoreOverallStatus::FullVerified,
            true,
            None,
            true,
            "Platform configuration, control-plane management facts, and declared native components verified into isolated target. Explicit activation with a new node identity is required before starting a node."
                .to_owned(),
        ),
        Ok(ComponentVerifyStatus::Failed) => (
            ComponentVerifyStatus::Failed,
            RestoreOverallStatus::Failed,
            false,
            Some("native component verification failed".to_owned()),
            false,
            "Declared native component verification failed; overall restore failed without downgrading to platform-only."
                .to_owned(),
        ),
        Err(err) => (
            ComponentVerifyStatus::Failed,
            RestoreOverallStatus::Failed,
            false,
            Some(err.to_string()),
            false,
            "Declared native component is missing or corrupt; overall restore failed without downgrading manifest scope."
                .to_owned(),
        ),
    }
}

fn restore_declared_native(
    backup_dir: &Path,
    target_dir: &Path,
    manifest: &super::model::BackupManifest,
) -> Result<ComponentVerifyStatus, BackupError> {
    let status = verify_native_components(backup_dir, manifest)?;
    let NativeComponentManifest::Included { scopes, .. } = &manifest.components.native else {
        return Ok(status);
    };

    let restored_root = target_dir.join("native-restored");
    fs::create_dir_all(&restored_root).map_err(|source| BackupError::Io {
        context: "creating native-restored directory",
        source,
    })?;
    protect_private_directory(&restored_root)?;

    let mut seen_scopes = HashSet::with_capacity(scopes.len());
    for scope in scopes {
        super::native::validate_scope_id(&scope.scope_id)?;
        if !seen_scopes.insert(scope.scope_id.as_str()) {
            return Err(BackupError::InvalidManifest(format!(
                "duplicate native scope_id '{}' in manifest",
                scope.scope_id
            )));
        }
        let scope_src_root = ensure_safe_relative_path(&scope.relative_root)?;
        let scope_dst_root = restored_root.join(&scope.scope_id);
        if !scope_dst_root.starts_with(&restored_root) {
            return Err(BackupError::UnsafePath(format!(
                "native scope target {} escapes isolated restore root",
                scope.scope_id
            )));
        }
        fs::create_dir_all(&scope_dst_root).map_err(|source| BackupError::Io {
            context: "creating isolated native scope target directory",
            source,
        })?;
        protect_private_directory(&scope_dst_root)?;

        for entry in &scope.files {
            let file_rel = ensure_safe_relative_path(&entry.relative_path)?;
            let inner_rel: PathBuf = file_rel
                .strip_prefix(&scope_src_root)
                .map_err(|_| {
                    BackupError::UnsafePath(format!(
                        "native file {} escapes scope {}",
                        entry.relative_path, scope.relative_root
                    ))
                })?
                .to_path_buf();
            if inner_rel.components().next().is_none() {
                return Err(BackupError::UnsafePath(format!(
                    "native file {} has empty relative path inside scope {}",
                    entry.relative_path, scope.scope_id
                )));
            }
            let src = backup_dir.join(&file_rel);
            let meta = fs::symlink_metadata(&src).map_err(|source| {
                BackupError::NativeComponentFailed(format!(
                    "declared native file '{}' missing: {source}",
                    entry.relative_path
                ))
            })?;
            if is_reparse_or_symlink(&meta) || !meta.is_file() {
                return Err(BackupError::NativeComponentFailed(format!(
                    "declared native file '{}' is not a regular file",
                    entry.relative_path
                )));
            }
            let dst = scope_dst_root.join(&inner_rel);
            let (actual_sha, actual_len) = copy_regular_file_verified(&src, &dst)?;
            if actual_sha != entry.sha256 || actual_len != entry.size_bytes {
                return Err(BackupError::NativeComponentFailed(format!(
                    "restored native file '{}' digest mismatch",
                    entry.relative_path
                )));
            }
            let (src_sha, _) = sha256_file(&src)?;
            if src_sha != entry.sha256 {
                return Err(BackupError::NativeComponentFailed(format!(
                    "source native file '{}' digest mismatch",
                    entry.relative_path
                )));
            }
        }
    }
    Ok(ComponentVerifyStatus::Verified)
}
