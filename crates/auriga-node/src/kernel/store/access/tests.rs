use super::*;
use tempfile::TempDir;

fn data_dir() -> Result<TempDir> {
    let target = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
    fs::create_dir_all(&target)?;
    Ok(tempfile::tempdir_in(target)?)
}

fn issued(outcome: Refresh) -> Credentials {
    let Refresh::Issued(pair) = outcome else {
        panic!("expected successful refresh")
    };
    pair
}

#[test]
fn only_one_writer_persists_identity_and_reconciles_workspace_ids() -> Result<()> {
    let dir = data_dir()?;
    let first = dir.path().join("A");
    let second = dir.path().join("B");
    let store = AccessStore::open(dir.path(), Some(&[first, second.clone()]))?;
    assert!(AccessStore::open(dir.path(), None).is_err());
    let id = store.node_id().to_owned();
    let original = store.workspaces()?;
    assert_eq!(original.len(), 2);
    drop(store);

    let store = AccessStore::open(dir.path(), Some(std::slice::from_ref(&second)))?;
    assert_eq!(store.node_id(), id);
    let current = store.workspaces()?;
    assert_eq!(current.len(), 1);
    assert_eq!(current[0].workspace_id, original[1].workspace_id);
    drop(store);

    let store = AccessStore::open(dir.path(), None)?;
    assert_eq!(store.workspaces()?[0].root, second);
    Ok(())
}

#[test]
fn retry_survives_restart_without_extending_grace_or_storing_bearer_secrets() -> Result<()> {
    let dir = data_dir()?;
    let mut store = AccessStore::open(dir.path(), None)?;
    let before = store.pair("phone", 100)?;
    let after = issued(store.refresh(&before.refresh_token, 200)?);
    assert_ne!(after.refresh_token, before.refresh_token);
    assert_ne!(after.access_token, before.access_token);
    drop(store);

    let data = fs::read(dir.path().join("node.db"))?;
    for pair in [&before, &after] {
        for token in [&pair.access_token, &pair.refresh_token] {
            assert!(
                !data
                    .windows(token.len())
                    .any(|bytes| bytes == token.as_bytes())
            );
        }
    }
    let mut store = AccessStore::open(dir.path(), None)?;
    let retry = issued(store.refresh(&before.refresh_token, 211)?);
    assert_eq!(retry.access_token, after.access_token);
    assert_eq!(retry.refresh_token, after.refresh_token);
    assert_eq!(retry.expires_at, after.expires_at);
    assert!(store.authenticate(&before.access_token, 211)?.is_some());
    assert!(store.authenticate(&after.access_token, 211)?.is_some());
    assert!(matches!(
        store.refresh(&before.refresh_token, 212)?,
        Refresh::Revoked(id) if id == before.device_id
    ));
    assert!(!store.active(&before.device_id, 212)?);
    assert!(store.authenticate(&after.access_token, 212)?.is_none());
    assert!(matches!(
        store.refresh(&after.refresh_token, 212)?,
        Refresh::Rejected
    ));
    Ok(())
}

#[test]
fn only_proven_replay_revokes_the_corresponding_device() -> Result<()> {
    let dir = data_dir()?;
    let mut store = AccessStore::open(dir.path(), None)?;
    let a = store.pair("A", 100)?;
    let b = store.pair("B", 100)?;
    let next = issued(store.refresh(&a.refresh_token, 101)?);
    let current = issued(store.refresh(&next.refresh_token, 102)?);
    assert!(matches!(
        store.refresh(&current.access_token, 103)?,
        Refresh::Rejected
    ));
    assert!(store.active(&a.device_id, 103)?);
    assert!(matches!(
        store.refresh(&a.refresh_token, 104)?,
        Refresh::Revoked(id) if id == a.device_id
    ));
    assert!(store.authenticate(&current.access_token, 104)?.is_none());
    assert!(store.authenticate(&b.access_token, 104)?.is_some());
    assert!(store.revoke(&b.device_id)?);
    assert!(!store.revoke(&b.device_id)?);
    drop(store);
    let mut store = AccessStore::open(dir.path(), None)?;
    let devices = store.devices()?;
    assert_eq!(devices.len(), 2);
    assert!(devices.iter().all(|device| device.revoked));
    assert!(store.authenticate(&b.access_token, 105)?.is_none());
    assert!(matches!(
        store.refresh(&b.refresh_token, 105)?,
        Refresh::Rejected
    ));
    Ok(())
}

#[test]
fn unsupported_schema_is_rejected_before_changing_the_allowlist() -> Result<()> {
    let dir = data_dir()?;
    let root = dir.path().join("private");
    drop(AccessStore::open(
        dir.path(),
        Some(std::slice::from_ref(&root)),
    )?);
    let db = Connection::open(dir.path().join("node.db"))?;
    db.pragma_update(None, "user_version", 999)?;
    assert!(AccessStore::open(dir.path(), Some(&[dir.path().join("other")])).is_err());
    let persisted: String = db.query_row("SELECT root FROM workspaces", [], |r| r.get(0))?;
    assert_eq!(Path::new(&persisted), root);
    Ok(())
}

#[test]
fn independent_access_expiry_and_sliding_refresh_expiry() -> Result<()> {
    let dir = data_dir()?;
    let mut store = AccessStore::open(dir.path(), None)?;
    let before = store.pair("phone", 100)?;
    let after = issued(store.refresh(&before.refresh_token, 200)?);
    assert!(store.authenticate(&before.access_token, 999)?.is_some());
    assert!(store.authenticate(&before.access_token, 1000)?.is_none());
    assert!(store.authenticate(&after.access_token, 1000)?.is_some());
    let end = 200 + 30 * 24 * 60 * 60;
    assert!(store.active(&after.device_id, end - 1)?);
    assert!(!store.active(&after.device_id, end)?);
    assert!(matches!(
        store.refresh(&after.refresh_token, end)?,
        Refresh::Rejected
    ));
    Ok(())
}
