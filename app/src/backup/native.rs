//! Native component quiescence and two-phase anti-drift export guards.
use std::{
    collections::{BTreeMap, HashSet},
    fs::{self, OpenOptions},
    io::Read,
    path::{Path, PathBuf},
    time::SystemTime,
};

use fs4::FileExt;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

use crate::platform::protect_private_directory;

use super::{
    error::BackupError,
    model::{
        NativeBackupSpec, NativeComponentManifest, NativeFileManifestEntry,
        NativeScopeManifestEntry, NativeScopeSpec,
    },
    snapshot::{
        check_no_reparse_ancestors, copy_regular_file_verified, is_reparse_or_symlink,
        paths_overlap, sha256_file,
    },
};

#[derive(Clone, Debug, Eq, PartialEq)]
struct FileFingerprint {
    size_bytes: u64,
    sha256: String,
    modified: Option<SystemTime>,
}

#[cfg(test)]
type ConcurrentHook = Box<dyn FnOnce(&Path) + Send>;

#[cfg(test)]
fn concurrent_hook_slots() -> &'static std::sync::Mutex<BTreeMap<PathBuf, ConcurrentHook>> {
    static HOOKS: std::sync::OnceLock<std::sync::Mutex<BTreeMap<PathBuf, ConcurrentHook>>> =
        std::sync::OnceLock::new();
    HOOKS.get_or_init(|| std::sync::Mutex::new(BTreeMap::new()))
}

#[cfg(test)]
fn hook_scope_key(source_path: &Path) -> PathBuf {
    fs::canonicalize(source_path).unwrap_or_else(|_| source_path.to_path_buf())
}

#[cfg(test)]
pub(crate) struct NativeConcurrentHookGuard {
    scope_key: PathBuf,
}

#[cfg(test)]
impl Drop for NativeConcurrentHookGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = concurrent_hook_slots().lock() {
            guard.remove(&self.scope_key);
        }
    }
}

#[cfg(test)]
pub(crate) fn inject_concurrent_mutation_for_test<F>(
    source_path: &Path,
    f: F,
) -> NativeConcurrentHookGuard
where
    F: FnOnce(&Path) + Send + 'static,
{
    let scope_key = hook_scope_key(source_path);
    concurrent_hook_slots()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert(scope_key.clone(), Box::new(f));
    NativeConcurrentHookGuard { scope_key }
}

#[cfg(test)]
fn run_concurrent_hook_if_any(source_path: &Path) {
    let scope_key = hook_scope_key(source_path);
    let hook = concurrent_hook_slots()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .remove(&scope_key);
    if let Some(f) = hook {
        f(source_path);
    }
}

const TRANSCRIPT_CACHE_SIGNATURES: [&str; 4] = [
    "transcript_cache_meta",
    "transcript_sessions",
    "transcript_records",
    "transcript_turns",
];

pub(crate) fn validate_scope_id(scope_id: &str) -> Result<(), BackupError> {
    if scope_id.is_empty()
        || scope_id.len() > 64
        || !scope_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(BackupError::UnsafePath(format!(
            "invalid native scope_id: {scope_id}"
        )));
    }
    Ok(())
}

fn check_not_transcript_cache_impostor(
    source_path: &Path,
    node_data_dir: &Path,
) -> Result<(), BackupError> {
    if paths_overlap(source_path, node_data_dir)? {
        return Err(BackupError::NativeQuiescenceFailed(format!(
            "native scope source {} overlaps node data_dir {}",
            source_path.display(),
            node_data_dir.display()
        )));
    }
    if let Some(name) = source_path.file_name().and_then(|n| n.to_str())
        && name.to_ascii_lowercase().starts_with("transcript-cache")
    {
        return Err(BackupError::NativeQuiescenceFailed(format!(
            "transcript-cache file {} cannot be exported as a native component",
            source_path.display()
        )));
    }
    Ok(())
}

async fn check_sqlite_file_not_transcript_cache(path: &Path) -> Result<(), BackupError> {
    if let Some(name) = path.file_name().and_then(|n| n.to_str())
        && name.to_ascii_lowercase().starts_with("transcript-cache")
    {
        return Err(BackupError::NativeQuiescenceFailed(format!(
            "transcript-cache file {} cannot be exported as a native component",
            path.display()
        )));
    }
    let mut header = [0_u8; 16];
    let mut file = fs::File::open(path).map_err(|source| BackupError::Io {
        context: "inspecting native file header",
        source,
    })?;
    let read = file.read(&mut header).map_err(|source| BackupError::Io {
        context: "reading native file header",
        source,
    })?;
    if read < 16 || &header != b"SQLite format 3\0" {
        return Ok(());
    }
    let options = SqliteConnectOptions::new()
        .filename(path)
        .read_only(true)
        .create_if_missing(false);
    let Ok(pool) = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
    else {
        return Ok(());
    };
    let count: Result<i64, sqlx::Error> = sqlx::query_scalar(
        "SELECT COUNT(*) FROM main.sqlite_schema WHERE type='table' AND name IN (?,?,?,?)",
    )
    .bind(TRANSCRIPT_CACHE_SIGNATURES[0])
    .bind(TRANSCRIPT_CACHE_SIGNATURES[1])
    .bind(TRANSCRIPT_CACHE_SIGNATURES[2])
    .bind(TRANSCRIPT_CACHE_SIGNATURES[3])
    .fetch_one(&pool)
    .await;
    pool.close().await;
    if let Ok(found) = count
        && found > 0
    {
        return Err(BackupError::NativeQuiescenceFailed(format!(
            "SQLite file {} contains transcript-cache tables and cannot masquerade as native data",
            path.display()
        )));
    }
    Ok(())
}

fn check_source_lock_not_busy(lock_dir: &Path) -> Result<(), BackupError> {
    check_no_reparse_ancestors(lock_dir)?;
    let lock_path = lock_dir.join(".node.lock");
    match fs::symlink_metadata(&lock_path) {
        Ok(meta) => {
            if is_reparse_or_symlink(&meta) || !meta.is_file() {
                return Err(BackupError::UnsafePath(format!(
                    "unsafe lock entry at {}",
                    lock_path.display()
                )));
            }
            let file = OpenOptions::new()
                .read(true)
                .write(true)
                .open(&lock_path)
                .map_err(|source| BackupError::Io {
                    context: "probing source node lock",
                    source,
                })?;
            match FileExt::try_lock(&file) {
                Ok(()) => {
                    let _ = FileExt::unlock(&file);
                    Ok(())
                }
                Err(_) => Err(BackupError::NativeQuiescenceFailed(format!(
                    "native source lock {} is currently held by a running process",
                    lock_dir.display()
                ))),
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(BackupError::Io {
            context: "inspecting source lock file",
            source,
        }),
    }
}

fn collect_tree_fingerprints(
    root: &Path,
) -> Result<BTreeMap<String, (PathBuf, FileFingerprint)>, BackupError> {
    let mut map = BTreeMap::new();
    let meta = fs::symlink_metadata(root).map_err(|source| BackupError::Io {
        context: "inspecting native source directory",
        source,
    })?;
    if is_reparse_or_symlink(&meta) || !meta.is_dir() {
        return Err(BackupError::NativeQuiescenceFailed(format!(
            "native source {} must be a plain directory",
            root.display()
        )));
    }
    walk_tree(root, root, &mut map)?;
    Ok(map)
}

fn walk_tree(
    base: &Path,
    current: &Path,
    out: &mut BTreeMap<String, (PathBuf, FileFingerprint)>,
) -> Result<(), BackupError> {
    let entries = fs::read_dir(current).map_err(|source| BackupError::Io {
        context: "listing native source directory",
        source,
    })?;
    for entry in entries {
        let entry = entry.map_err(|source| BackupError::Io {
            context: "reading native source directory entry",
            source,
        })?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path).map_err(|source| BackupError::Io {
            context: "inspecting native source entry",
            source,
        })?;
        if is_reparse_or_symlink(&meta) {
            return Err(BackupError::UnsafePath(format!(
                "symlink or reparse point forbidden in native source: {}",
                path.display()
            )));
        }
        if meta.is_dir() {
            walk_tree(base, &path, out)?;
        } else if meta.is_file() {
            let rel = path
                .strip_prefix(base)
                .map_err(|_| BackupError::UnsafePath("failed stripping native prefix".to_owned()))?
                .to_string_lossy()
                .replace('\\', "/");
            let (sha256, size_bytes) = sha256_file(&path)?;
            let modified = meta.modified().ok();
            out.insert(
                rel,
                (
                    path,
                    FileFingerprint {
                        size_bytes,
                        sha256,
                        modified,
                    },
                ),
            );
        } else {
            return Err(BackupError::UnsafePath(format!(
                "unsupported non-file entry in native source: {}",
                path.display()
            )));
        }
    }
    Ok(())
}

async fn export_single_scope(
    scope: &NativeScopeSpec,
    backup_root: &Path,
    node_data_dir: &Path,
) -> Result<NativeScopeManifestEntry, BackupError> {
    validate_scope_id(&scope.scope_id)?;
    if scope.consistency_mode != "quiescent_snapshot" && scope.consistency_mode != "verified_export"
    {
        return Err(BackupError::NativeQuiescenceFailed(format!(
            "scope {} consistency_mode '{}' is not a verified consistency path",
            scope.scope_id, scope.consistency_mode
        )));
    }
    if !scope.quiescence_attested {
        return Err(BackupError::NativeQuiescenceFailed(format!(
            "scope {} cannot prove quiescence (quiescence_attested=false)",
            scope.scope_id
        )));
    }
    let source_path = Path::new(&scope.source_path);
    check_no_reparse_ancestors(source_path)?;
    check_not_transcript_cache_impostor(source_path, node_data_dir)?;
    if let Some(lock_dir) = &scope.source_lock_dir {
        check_source_lock_not_busy(Path::new(lock_dir))?;
    }

    let before = collect_tree_fingerprints(source_path)?;
    for (path, _) in before.values() {
        check_sqlite_file_not_transcript_cache(path).await?;
    }

    let relative_root = format!("native/{}", scope.scope_id);
    let dest_root = backup_root.join("native").join(&scope.scope_id);
    fs::create_dir_all(&dest_root).map_err(|source| BackupError::Io {
        context: "creating native scope backup directory",
        source,
    })?;
    protect_private_directory(&dest_root)?;

    let mut files = Vec::with_capacity(before.len());
    for (rel, (src_path, fp)) in &before {
        let rel_path = format!("{relative_root}/{rel}");
        let dst_path = dest_root.join(rel);
        let (copied_sha, copied_size) = copy_regular_file_verified(src_path, &dst_path)?;
        if copied_sha != fp.sha256 || copied_size != fp.size_bytes {
            return Err(BackupError::NativeQuiescenceFailed(format!(
                "concurrent modification detected while copying {rel}"
            )));
        }
        files.push(NativeFileManifestEntry {
            relative_path: rel_path,
            sha256: copied_sha,
            size_bytes: copied_size,
        });
    }

    // Run optional test concurrency hook right before second scan.
    #[cfg(test)]
    run_concurrent_hook_if_any(source_path);

    // Second full pass on source tree to prove no concurrent writes, additions, or deletions occurred.
    let after = collect_tree_fingerprints(source_path)?;
    if after.len() != before.len() {
        return Err(BackupError::NativeQuiescenceFailed(format!(
            "concurrent file addition or deletion detected in native scope {}",
            scope.scope_id
        )));
    }
    for (rel, (_, fp_before)) in &before {
        let Some((_, fp_after)) = after.get(rel) else {
            return Err(BackupError::NativeQuiescenceFailed(format!(
                "native file {rel} disappeared during backup"
            )));
        };
        if fp_after.sha256 != fp_before.sha256
            || fp_after.size_bytes != fp_before.size_bytes
            || fp_after.modified != fp_before.modified
        {
            return Err(BackupError::NativeQuiescenceFailed(format!(
                "concurrent modification detected in native file {rel} during backup"
            )));
        }
    }

    Ok(NativeScopeManifestEntry {
        scope_id: scope.scope_id.clone(),
        source_kind: scope.source_kind.clone(),
        consistency_mode: scope.consistency_mode.clone(),
        quiescence_attested: scope.quiescence_attested,
        relative_root,
        files,
    })
}

/// Exports verified quiescent native scopes into `backup_root/native/`.
///
/// # Errors
///
/// Returns `BackupError::NativeQuiescenceFailed` or `BackupError::UnsafePath` if any scope is empty,
/// duplicate, overlaps `node_data_dir`, contains transcript cache artifacts, lacks quiescence
/// attestation, or mutates concurrently during the two-phase snapshot.
pub(crate) async fn export_native_scopes(
    spec: &NativeBackupSpec,
    backup_root: &Path,
    node_data_dir: &Path,
) -> Result<NativeComponentManifest, BackupError> {
    if spec.scopes.is_empty() {
        return Err(BackupError::NativeQuiescenceFailed(
            "native backup spec declared zero scopes".to_owned(),
        ));
    }
    let mut seen_ids = HashSet::new();
    let mut scopes = Vec::with_capacity(spec.scopes.len());
    let native_base = backup_root.join("native");
    fs::create_dir_all(&native_base).map_err(|source| BackupError::Io {
        context: "creating native backup root directory",
        source,
    })?;
    protect_private_directory(&native_base)?;

    for scope in &spec.scopes {
        if !seen_ids.insert(scope.scope_id.as_str()) {
            return Err(BackupError::NativeQuiescenceFailed(format!(
                "duplicate native scope_id: {}",
                scope.scope_id
            )));
        }
        scopes.push(export_single_scope(scope, backup_root, node_data_dir).await?);
    }

    let summary_mode = if scopes
        .iter()
        .all(|s| s.consistency_mode == "verified_export")
    {
        "verified_export"
    } else {
        "quiescent_snapshot"
    };
    Ok(NativeComponentManifest::Included {
        consistency_mode: summary_mode.to_owned(),
        scopes,
    })
}
