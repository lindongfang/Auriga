//! Consistent snapshot helpers, path-safety guards, and two-phase backup creation.
use std::{
    fs::{self, File, OpenOptions},
    future::Future,
    io::{Read, Write},
    path::{Component, Path, PathBuf},
    pin::Pin,
    time::{SystemTime, UNIX_EPOCH},
};

use serde::Serialize;
use sha2::{Digest, Sha256};
use sqlx::Row;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};

use crate::{
    config::NodeConfig,
    data_dir::DataDirectory,
    domain::EntityId,
    error::AppError,
    platform::{protect_private_directory, protect_private_file},
    random,
    session_storage::schema,
    storage::SCHEMA_VERSION,
};

use super::{
    error::BackupError,
    model::{
        BackupManifest, CompletionState, FIXED_EXCLUSIONS, MANIFEST_VERSION, ManifestComponents,
        NativeBackupSpec, NativeComponentManifest, PlatformConfigComponent, PlatformConfigSnapshot,
        PlatformManagementComponent, RecoveryPromise, SourceNodeInfo,
        TranscriptCachePolicySnapshot,
    },
    native::export_native_scopes,
    verify::verify_backup_dir,
};

#[cfg(test)]
use std::{
    collections::BTreeSet,
    sync::{Mutex, OnceLock},
};

#[cfg(test)]
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum BackupFault {
    AbortBeforeFinalize,
}

#[cfg(test)]
fn fault_scope_key(dir: &Path) -> PathBuf {
    if let Ok(canon) = fs::canonicalize(dir) {
        return canon;
    }
    if let (Some(parent), Some(name)) = (dir.parent(), dir.file_name())
        && let Ok(canon_parent) = fs::canonicalize(parent)
    {
        return canon_parent.join(name);
    }
    dir.to_path_buf()
}

#[cfg(test)]
fn fault_slots() -> &'static Mutex<BTreeSet<(PathBuf, BackupFault)>> {
    static SLOTS: OnceLock<Mutex<BTreeSet<(PathBuf, BackupFault)>>> = OnceLock::new();
    SLOTS.get_or_init(|| Mutex::new(BTreeSet::new()))
}

#[cfg(test)]
pub(crate) struct BackupFaultGuard {
    scope_key: PathBuf,
    fault: BackupFault,
}

#[cfg(test)]
impl Drop for BackupFaultGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = fault_slots().lock() {
            guard.remove(&(self.scope_key.clone(), self.fault));
        }
    }
}

#[cfg(test)]
pub(crate) fn inject_fault_for_test(output_dir: &Path, fault: BackupFault) -> BackupFaultGuard {
    let scope_key = fault_scope_key(output_dir);
    fault_slots()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert((scope_key.clone(), fault));
    BackupFaultGuard { scope_key, fault }
}

#[cfg(test)]
fn check_fault(output_dir: &Path, target: BackupFault) -> Result<(), BackupError> {
    let scope_key = fault_scope_key(output_dir);
    let mut guard = fault_slots()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if guard.remove(&(scope_key, target)) {
        drop(guard);
        return Err(BackupError::InvalidManifest(
            "injected backup interruption before manifest completion".to_owned(),
        ));
    }
    Ok(())
}

/// Callback type for requesting an online consistent snapshot from a running node.
pub type OnlineSnapshotFn<'a> = &'a mut (
            dyn FnMut(&Path) -> Pin<Box<dyn Future<Output = Result<(), BackupError>> + Send>> + Send
        );

pub(crate) fn now_millis() -> Result<i64, BackupError> {
    let duration = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| BackupError::UnsafePath("system clock precedes UNIX epoch".to_owned()))?;
    i64::try_from(duration.as_millis())
        .map_err(|_| BackupError::UnsafePath("system clock milliseconds overflow".to_owned()))
}

pub(crate) fn now_seconds() -> Result<i64, BackupError> {
    let duration = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| BackupError::UnsafePath("system clock precedes UNIX epoch".to_owned()))?;
    i64::try_from(duration.as_secs())
        .map_err(|_| BackupError::UnsafePath("system clock seconds overflow".to_owned()))
}

pub(crate) fn new_entity_id() -> Result<EntityId, BackupError> {
    let raw = random::bytes::<16>()?;
    Ok(EntityId::from_bytes(raw))
}

pub(crate) fn is_reparse_or_symlink(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    metadata.file_type().is_symlink()
}

pub(crate) fn check_no_reparse_ancestors(path: &Path) -> Result<(), BackupError> {
    let mut current = PathBuf::new();
    for component in path.components() {
        current.push(component.as_os_str());
        if matches!(
            component,
            Component::Prefix(_) | Component::RootDir | Component::CurDir | Component::ParentDir
        ) {
            continue;
        }
        match fs::symlink_metadata(&current) {
            Ok(meta) => {
                if is_reparse_or_symlink(&meta) {
                    return Err(BackupError::UnsafePath(format!(
                        "symlink or reparse point is forbidden at {}",
                        current.display()
                    )));
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => break,
            Err(source) => {
                return Err(BackupError::Io {
                    context: "inspecting path components",
                    source,
                });
            }
        }
    }
    Ok(())
}

pub(crate) fn ensure_safe_relative_path(raw: &str) -> Result<PathBuf, BackupError> {
    if raw.is_empty() || raw.contains('\0') {
        return Err(BackupError::UnsafePath(
            "relative manifest path is empty or contains NUL".to_owned(),
        ));
    }
    let path = Path::new(raw);
    if path.is_absolute() {
        return Err(BackupError::UnsafePath(format!(
            "manifest path must be relative: {raw}"
        )));
    }
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => out.push(part),
            Component::CurDir
            | Component::ParentDir
            | Component::RootDir
            | Component::Prefix(_) => {
                return Err(BackupError::UnsafePath(format!(
                    "manifest path contains forbidden component: {raw}"
                )));
            }
        }
    }
    if out.as_os_str().is_empty() {
        return Err(BackupError::UnsafePath(format!(
            "manifest path resolves empty: {raw}"
        )));
    }
    Ok(out)
}

pub(crate) fn resolve_comparable_path(path: &Path) -> Result<PathBuf, BackupError> {
    if path.exists() {
        return fs::canonicalize(path).map_err(|source| BackupError::Io {
            context: "canonicalizing existing path",
            source,
        });
    }
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|source| BackupError::Io {
                context: "reading current working directory",
                source,
            })?
            .join(path)
    };
    let mut suffix = Vec::new();
    let mut probe = abs.as_path();
    while !probe.exists() {
        let Some(name) = probe.file_name() else {
            break;
        };
        suffix.push(name.to_os_string());
        let Some(parent) = probe.parent() else {
            break;
        };
        probe = parent;
    }
    let mut base = if probe.exists() {
        fs::canonicalize(probe).map_err(|source| BackupError::Io {
            context: "canonicalizing existing path ancestor",
            source,
        })?
    } else {
        abs
    };
    for part in suffix.into_iter().rev() {
        base.push(part);
    }
    Ok(base)
}

pub(crate) fn paths_overlap(a: &Path, b: &Path) -> Result<bool, BackupError> {
    let ca = resolve_comparable_path(a)?;
    let cb = resolve_comparable_path(b)?;
    Ok(ca == cb || ca.starts_with(&cb) || cb.starts_with(&ca))
}

pub(crate) fn prepare_empty_target_dir(
    dir: &Path,
    forbidden_peers: &[&Path],
) -> Result<PathBuf, BackupError> {
    check_no_reparse_ancestors(dir)?;
    for peer in forbidden_peers {
        if paths_overlap(dir, peer)? {
            return Err(BackupError::IsolationViolation(format!(
                "target directory {} overlaps protected directory {}",
                dir.display(),
                peer.display()
            )));
        }
    }
    match fs::symlink_metadata(dir) {
        Ok(meta) => {
            if is_reparse_or_symlink(&meta) || !meta.is_dir() {
                return Err(BackupError::UnsafePath(format!(
                    "target {} must be a plain directory",
                    dir.display()
                )));
            }
            let mut entries = fs::read_dir(dir).map_err(|source| BackupError::Io {
                context: "reading target directory",
                source,
            })?;
            if entries
                .next()
                .transpose()
                .map_err(|source| BackupError::Io {
                    context: "inspecting target directory",
                    source,
                })?
                .is_some()
            {
                return Err(BackupError::IsolationViolation(format!(
                    "target directory {} is not empty",
                    dir.display()
                )));
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir_all(dir).map_err(|source| BackupError::Io {
                context: "creating target directory",
                source,
            })?;
        }
        Err(source) => {
            return Err(BackupError::Io {
                context: "checking target directory",
                source,
            });
        }
    }
    let canonical = fs::canonicalize(dir).map_err(|source| BackupError::Io {
        context: "canonicalizing target directory",
        source,
    })?;
    check_no_reparse_ancestors(&canonical)?;
    protect_private_directory(&canonical)?;
    Ok(canonical)
}

pub(crate) fn sha256_file(path: &Path) -> Result<(String, u64), BackupError> {
    let meta = fs::symlink_metadata(path).map_err(|source| BackupError::Io {
        context: "inspecting file metadata for digest",
        source,
    })?;
    if is_reparse_or_symlink(&meta) || !meta.is_file() {
        return Err(BackupError::UnsafePath(format!(
            "expected regular file at {}",
            path.display()
        )));
    }
    let mut file = File::open(path).map_err(|source| BackupError::Io {
        context: "opening file for digest",
        source,
    })?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0_u8; 64 * 1024].into_boxed_slice();
    let mut total = 0_u64;
    loop {
        let read = file.read(&mut buf).map_err(|source| BackupError::Io {
            context: "reading file for digest",
            source,
        })?;
        if read == 0 {
            break;
        }
        hasher.update(&buf[..read]);
        total = total.saturating_add(u64::try_from(read).unwrap_or(u64::MAX));
    }
    Ok((hex::encode(hasher.finalize()), total))
}

pub(crate) fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<(), BackupError> {
    let bytes = serde_json::to_vec_pretty(value).map_err(|source| BackupError::Json {
        context: "serializing JSON document",
        source,
    })?;
    let nonce = random::hex(8)?;
    let tmp = path.with_extension(format!("tmp-{nonce}"));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .map_err(|source| BackupError::Io {
            context: "creating staging JSON file",
            source,
        })?;
    if let Err(err) = protect_private_file(&tmp) {
        drop(file);
        let _ = fs::remove_file(&tmp);
        return Err(BackupError::Platform(err));
    }
    if let Err(source) = file.write_all(&bytes).and_then(|()| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(&tmp);
        return Err(BackupError::Io {
            context: "writing staging JSON file",
            source,
        });
    }
    drop(file);
    if let Err(source) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(BackupError::Io {
            context: "committing JSON file",
            source,
        });
    }
    protect_private_file(path)?;
    Ok(())
}

/// Validates an isolated standalone control-plane SQLite database file (Schema 17, integrity,
/// foreign keys, absence of transcript cache tables) and returns the persisted `node_id`.
///
/// # Errors
///
/// Returns `BackupError` if the file is missing, fails integrity/foreign-key/schema checks,
/// lacks `node_meta`, or contains transcript cache tables.
pub(crate) async fn validate_control_plane_sqlite(db_path: &Path) -> Result<String, BackupError> {
    let meta = fs::symlink_metadata(db_path).map_err(|source| BackupError::Io {
        context: "inspecting control-plane SQLite snapshot",
        source,
    })?;
    if is_reparse_or_symlink(&meta) || !meta.is_file() {
        return Err(BackupError::UnsafePath(format!(
            "SQLite snapshot {} must be a plain file",
            db_path.display()
        )));
    }
    let options = SqliteConnectOptions::new()
        .filename(db_path)
        .read_only(true)
        .create_if_missing(false)
        .foreign_keys(true);
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await?;

    let check_result: Result<String, BackupError> = async {
        let mut conn = pool.acquire().await?;
        let integrity: String = sqlx::query_scalar("PRAGMA integrity_check")
            .fetch_one(&mut *conn)
            .await?;
        if integrity != "ok" {
            return Err(BackupError::CorruptComponent(format!(
                "SQLite integrity_check failed: {integrity}"
            )));
        }
        let user_version: i64 = sqlx::query_scalar("PRAGMA user_version")
            .fetch_one(&mut *conn)
            .await?;
        if user_version != SCHEMA_VERSION {
            return Err(BackupError::CorruptComponent(format!(
                "expected control-plane schema_version {SCHEMA_VERSION}, got {user_version}"
            )));
        }
        let has_transcript_tables: i64 = sqlx::query_scalar(
            "SELECT EXISTS(
                SELECT 1 FROM main.sqlite_schema
                WHERE type='table'
                  AND name IN ('transcript_cache_meta','transcript_sessions','transcript_records','transcript_turns')
            )",
        )
        .fetch_one(&mut *conn)
        .await?;
        if has_transcript_tables != 0 {
            return Err(BackupError::ProhibitedArtifact(
                "control-plane snapshot unexpectedly contains transcript-cache tables".to_owned(),
            ));
        }
        schema::validate_connection(&mut conn, SCHEMA_VERSION).await?;
        if !sqlx::query("PRAGMA main.foreign_key_check")
            .fetch_all(&mut *conn)
            .await?
            .is_empty()
        {
            return Err(BackupError::CorruptComponent(
                "PRAGMA foreign_key_check reported violations".to_owned(),
            ));
        }
        let row = sqlx::query("SELECT node_id FROM main.node_meta WHERE singleton = 1")
            .fetch_optional(&mut *conn)
            .await?
            .ok_or_else(|| {
                BackupError::CorruptComponent("node_meta singleton missing in snapshot".to_owned())
            })?;
        let node_id: String = row.try_get("node_id")?;
        if node_id.is_empty() {
            return Err(BackupError::CorruptComponent(
                "node_meta.node_id is empty in snapshot".to_owned(),
            ));
        }
        Ok(node_id)
    }
    .await;

    pool.close().await;
    check_result
}

/// Exports an offline consistent SQLite snapshot by opening the source database inside a newly
/// acquired `DataDirectory` lock and running `VACUUM INTO`.
async fn export_offline_sqlite_snapshot(
    data_dir: &Path,
    destination: &Path,
) -> Result<(), BackupError> {
    let owned_dir = DataDirectory::acquire(data_dir).map_err(|err| match err {
        AppError::DataDirectoryBusy => BackupError::Ipc(
            "data directory is currently locked by a running node without online snapshot callback"
                .to_owned(),
        ),
        AppError::Platform(e) => BackupError::Platform(e),
        AppError::Io { context, source } => BackupError::Io { context, source },
        other => BackupError::Ipc(other.to_string()),
    })?;
    let source_db = owned_dir.database_path();
    if !source_db.is_file() {
        let _ = owned_dir.unlock();
        return Err(BackupError::CorruptComponent(format!(
            "source database {} does not exist",
            source_db.display()
        )));
    }
    let destination_str = destination.to_str().ok_or_else(|| {
        BackupError::UnsafePath("destination path must be valid UTF-8".to_owned())
    })?;
    let options = SqliteConnectOptions::new()
        .filename(&source_db)
        .create_if_missing(false)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Full)
        .foreign_keys(true);
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await?;
    let res = sqlx::query("VACUUM INTO ?")
        .bind(destination_str)
        .execute(&pool)
        .await;
    pool.close().await;
    let _ = owned_dir.unlock();
    res?;
    Ok(())
}

/// Creates a consistent backup package in `output_dir` from `config`.
///
/// Uses the `online_snapshot` IPC callback when the node is running, or offline `DataDirectory`
/// exclusive lock otherwise, optionally including verified quiescent native scopes.
///
/// # Errors
///
/// Returns `BackupError` if directory guards fail, snapshot export or validation fails, native
/// quiescence cannot be proven, or manifest finalization is interrupted.
pub async fn create_backup(
    config: &NodeConfig,
    output_dir: &Path,
    native_spec: Option<&NativeBackupSpec>,
    mut online_snapshot: Option<OnlineSnapshotFn<'_>>,
) -> Result<BackupManifest, BackupError> {
    let canonical_output = prepare_empty_target_dir(output_dir, &[&config.data_dir])?;
    let platform_dir = canonical_output.join("platform");
    fs::create_dir_all(&platform_dir).map_err(|source| BackupError::Io {
        context: "creating platform backup subdirectory",
        source,
    })?;
    protect_private_directory(&platform_dir)?;

    let backup_id = new_entity_id()?.encode();
    let created_at_ms = now_millis()?;
    let manifest_path = canonical_output.join("manifest.json");

    // Stage 1: write an explicitly incomplete manifest before exporting components so any
    // interruption leaves a non-complete marker that verification/restore strictly rejects.
    let mut manifest = BackupManifest {
        manifest_version: MANIFEST_VERSION,
        backup_id,
        created_at_ms,
        completion_state: CompletionState::Incomplete,
        source_node: SourceNodeInfo {
            node_id: String::new(),
            control_plane_schema_version: SCHEMA_VERSION,
            acp_remote_version: crate::version().to_owned(),
        },
        recovery_promise: RecoveryPromise {
            platform_management_included: true,
            native_sessions_included: native_spec.is_some(),
            transcript_cache_excluded: true,
            ephemeral_control_state_excluded: true,
            identity_private_key_excluded: true,
            restores_chat_history_or_model_context: false,
        },
        components: ManifestComponents {
            platform_config: PlatformConfigComponent {
                status: "pending".to_owned(),
                relative_path: "platform/config-snapshot.json".to_owned(),
                sha256: String::new(),
                size_bytes: 0,
            },
            platform_management: PlatformManagementComponent {
                status: "pending".to_owned(),
                relative_path: "platform/node.sqlite3".to_owned(),
                schema_version: SCHEMA_VERSION,
                sha256: String::new(),
                size_bytes: 0,
            },
            native: NativeComponentManifest::NotIncluded {
                reason: "not_requested_or_unverified".to_owned(),
                scopes: Vec::new(),
            },
        },
        exclusions: FIXED_EXCLUSIONS.iter().map(|s| (*s).to_owned()).collect(),
    };
    write_json_atomic(&manifest_path, &manifest)?;

    let result = create_backup_inner(
        config,
        &canonical_output,
        &platform_dir,
        native_spec,
        &mut online_snapshot,
        &mut manifest,
    )
    .await;

    if let Err(err) = result {
        manifest.completion_state = CompletionState::Failed;
        let _ = write_json_atomic(&manifest_path, &manifest);
        return Err(err);
    }

    #[cfg(test)]
    check_fault(&canonical_output, BackupFault::AbortBeforeFinalize)?;

    manifest.completion_state = CompletionState::Complete;
    write_json_atomic(&manifest_path, &manifest)?;

    // Self-verify the committed package before returning success.
    let report = verify_backup_dir(&canonical_output).await?;
    if !report.valid {
        manifest.completion_state = CompletionState::Failed;
        let _ = write_json_atomic(&manifest_path, &manifest);
        return Err(BackupError::CorruptComponent(
            report
                .failure_reason
                .unwrap_or_else(|| "post-backup verification failed".to_owned()),
        ));
    }

    Ok(manifest)
}

async fn create_backup_inner(
    config: &NodeConfig,
    canonical_output: &Path,
    platform_dir: &Path,
    native_spec: Option<&NativeBackupSpec>,
    online_snapshot: &mut Option<OnlineSnapshotFn<'_>>,
    manifest: &mut BackupManifest,
) -> Result<(), BackupError> {
    let tc = config.transcript_cache();
    let cfg_snapshot = PlatformConfigSnapshot {
        canonical_origin: config.canonical_origin.clone(),
        listen: config.listen.to_string(),
        transcript_cache: TranscriptCachePolicySnapshot {
            retention_days: tc.retention_days,
            max_bytes: tc.max_bytes,
        },
        tls_cert_configured: true,
        tls_key_excluded: true,
    };
    let cfg_path = platform_dir.join("config-snapshot.json");
    write_json_atomic(&cfg_path, &cfg_snapshot)?;
    let (cfg_sha, cfg_len) = sha256_file(&cfg_path)?;
    manifest.components.platform_config = PlatformConfigComponent {
        status: "included".to_owned(),
        relative_path: "platform/config-snapshot.json".to_owned(),
        sha256: cfg_sha,
        size_bytes: cfg_len,
    };

    let db_dest = platform_dir.join("node.sqlite3");
    if let Some(cb) = online_snapshot.as_deref_mut() {
        cb(&db_dest).await?;
    } else {
        export_offline_sqlite_snapshot(&config.data_dir, &db_dest).await?;
    }
    protect_private_file(&db_dest)?;
    let node_id = validate_control_plane_sqlite(&db_dest).await?;
    let (db_sha, db_len) = sha256_file(&db_dest)?;
    manifest.source_node.node_id = node_id;
    manifest.components.platform_management = PlatformManagementComponent {
        status: "included".to_owned(),
        relative_path: "platform/node.sqlite3".to_owned(),
        schema_version: SCHEMA_VERSION,
        sha256: db_sha,
        size_bytes: db_len,
    };

    if let Some(spec) = native_spec {
        let native_manifest =
            export_native_scopes(spec, canonical_output, &config.data_dir).await?;
        manifest.recovery_promise.native_sessions_included = true;
        manifest
            .recovery_promise
            .restores_chat_history_or_model_context = true;
        manifest.components.native = native_manifest;
    } else {
        manifest.recovery_promise.native_sessions_included = false;
        manifest
            .recovery_promise
            .restores_chat_history_or_model_context = false;
        manifest.components.native = NativeComponentManifest::NotIncluded {
            reason: "platform_only_no_verified_native_export_configured".to_owned(),
            scopes: Vec::new(),
        };
    }
    Ok(())
}

pub(crate) fn copy_regular_file_verified(
    src: &Path,
    dst: &Path,
) -> Result<(String, u64), BackupError> {
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent).map_err(|source| BackupError::Io {
            context: "creating native backup subdirectory",
            source,
        })?;
        protect_private_directory(parent)?;
    }
    fs::copy(src, dst).map_err(|source| BackupError::Io {
        context: "copying native backup file",
        source,
    })?;
    protect_private_file(dst)?;
    sha256_file(dst)
}
