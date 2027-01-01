use crate::kernel::events::EventHub;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use tokio::sync::watch;

use anyhow::{Context, Result, anyhow, bail, ensure};
use hmac::{Hmac, Mac};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use sha2::{Digest, Sha256};

const ACCESS_TTL: i64 = 15 * 60;
pub const REFRESH_TTL_SECS: i64 = 30 * 24 * 60 * 60;
const RETRY_WINDOW: i64 = 12;

pub struct AccessStore {
    pub(super) db: Connection,
    pub(super) events: EventHub,
    pub(super) running: std::collections::HashMap<String, crate::kernel::session::RunningTurn>,
    pub(super) observations: std::collections::HashMap<String, crate::kernel::session::Observation>,
    pub(super) pending: std::collections::HashMap<String, crate::kernel::approval::Pending>,
    pub(super) changed: watch::Sender<()>,
    node_id: String,
    _writer_lock: File,
}

#[derive(Clone)]
pub struct Workspace {
    pub workspace_id: String,
    pub name: String,
    pub root: PathBuf,
}

pub struct Device {
    pub device_id: String,
    pub device_name: String,
    pub revoked: bool,
}

#[derive(Clone)]
pub struct Grant {
    pub device_id: String,
    pub expires_at: i64,
}

pub struct Credentials {
    pub device_id: String,
    pub access_token: String,
    pub refresh_token: String,
    pub expires_at: i64,
}

pub enum Refresh {
    Issued(Credentials),
    Rejected,
    Revoked(String),
}

pub(super) fn random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|error| anyhow!("系统随机数生成失败 {error}"))?;
    Ok(bytes)
}

fn digest(token: &str) -> [u8; 32] {
    Sha256::digest(token.as_bytes()).into()
}

impl Credentials {
    fn rotated(device_id: String, previous: &str, nonce: &[u8], issued_at: i64) -> Self {
        let derive = |label: &[u8]| {
            let mut mac = Hmac::<Sha256>::new_from_slice(previous.as_bytes())
                .expect("HMAC accepts arbitrary key lengths");
            mac.update(label);
            mac.update(nonce);
            hex::encode(mac.finalize().into_bytes())
        };
        Self {
            device_id,
            access_token: derive(b"auriga/access/v1"),
            refresh_token: derive(b"auriga/refresh/v1"),
            expires_at: issued_at + ACCESS_TTL,
        }
    }

    fn persist_hashes(&self, tx: &Transaction<'_>, now: i64) -> Result<()> {
        tx.execute("DELETE FROM access_grants WHERE expires_at <= ?1", [now])?;
        tx.execute(
            "INSERT INTO access_grants (digest, device_id, expires_at) VALUES (?1, ?2, ?3)",
            params![digest(&self.access_token), self.device_id, self.expires_at],
        )?;
        tx.execute(
            "INSERT INTO refresh_hashes (digest, device_id, generation)
             SELECT ?1, device_id, generation FROM paired_devices WHERE device_id = ?2",
            params![digest(&self.refresh_token), self.device_id],
        )?;
        Ok(())
    }
}

impl AccessStore {
    /// `None` 沿用已授权的工作区，`Some` 在启动事务内替换整份列表。
    pub fn open(dir: &Path, roots: Option<&[PathBuf]>) -> Result<Self> {
        fs::create_dir_all(dir)?;
        let writer_lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join("node.lock"))?;
        writer_lock.try_lock().context("无法独占节点数据目录")?;
        let mut db = Connection::open(dir.join("node.db"))?;
        let mode: String = db.query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))?;
        ensure!(mode == "wal", "节点存储需要支持 SQLite WAL 的文件系统");
        db.pragma_update(None, "foreign_keys", true)?;
        let tx = db.transaction()?;
        match tx.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0))? {
            0 => {
                tx.execute_batch(include_str!("../../../migrations/001_node_access.sql"))?;
                tx.execute(
                    "INSERT INTO node_identity (singleton, node_id) VALUES (1, ?1)",
                    [hex::encode(random::<16>()?)],
                )?;
            }
            1..=3 => {}
            version => bail!("不支持的节点数据库版本 {version}"),
        }
        if tx.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0))? == 1 {
            tx.execute_batch(include_str!("../../../migrations/002_control_events.sql"))?;
        }
        if tx.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0))? == 2 {
            tx.execute_batch(include_str!("../../../migrations/003_direct.sql"))?;
        }
        super::direct::recover(&tx)?;
        let observations = super::direct::recover_observations(&tx)?;
        let node_id = tx.query_row("SELECT node_id FROM node_identity", [], |row| row.get(0))?;
        if let Some(roots) = roots {
            replace_workspaces(&tx, roots)?;
        }
        tx.commit()?;
        Ok(Self {
            db,
            node_id,
            pending: Default::default(),
            running: Default::default(),
            observations,
            events: EventHub::new(hex::encode(random::<16>()?), 256, 1024),
            changed: watch::channel(()).0,
            _writer_lock: writer_lock,
        })
    }

    pub fn node_id(&self) -> &str {
        &self.node_id
    }

    pub fn workspaces(&self) -> Result<Vec<Workspace>> {
        let mut stmt = self
            .db
            .prepare("SELECT workspace_id, root FROM workspaces ORDER BY root")?;
        let rows = stmt.query_map([], |row| {
            let root = PathBuf::from(row.get::<_, String>(1)?);
            let name = root
                .file_name()
                .and_then(|part| part.to_str())
                .unwrap_or("工作区");
            Ok(Workspace {
                workspace_id: row.get(0)?,
                name: name.to_owned(),
                root,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn devices(&self) -> Result<Vec<Device>> {
        let mut stmt = self
            .db
            .prepare("SELECT device_id, device_name, revoked FROM paired_devices ORDER BY rowid")?;
        let rows = stmt.query_map([], |row| {
            Ok(Device {
                device_id: row.get(0)?,
                device_name: row.get(1)?,
                revoked: row.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn pair(&mut self, name: &str, now: i64) -> Result<Credentials> {
        let pair = Credentials {
            device_id: hex::encode(random::<16>()?),
            access_token: hex::encode(random::<32>()?),
            refresh_token: hex::encode(random::<32>()?),
            expires_at: now + ACCESS_TTL,
        };
        self.write(|tx| {
            tx.execute(
            "INSERT INTO paired_devices (device_id, device_name, issued_at) VALUES (?1, ?2, ?3)",
            params![pair.device_id, name, now],
        )?;
            pair.persist_hashes(tx, now)?;
            Ok((pair, Some(super::Change::Devices)))
        })
    }

    pub fn authenticate(&self, access: &str, now: i64) -> Result<Option<Grant>> {
        Ok(self.db.query_row(
            "SELECT device_id, expires_at FROM access_grants JOIN paired_devices USING (device_id)
             WHERE digest = ?1 AND expires_at > ?2 AND NOT revoked",
            params![digest(access), now],
            |row| Ok(Grant { device_id: row.get(0)?, expires_at: row.get(1)? }),
        ).optional()?)
    }

    pub fn active(&self, id: &str, now: i64) -> Result<bool> {
        Ok(self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM paired_devices
              WHERE device_id = ?1 AND NOT revoked AND issued_at > ?2)",
            params![id, now - REFRESH_TTL_SECS],
            |row| row.get(0),
        )?)
    }

    pub fn revoke(&mut self, id: &str) -> Result<bool> {
        self.write(|tx| {
            let changed = revoke(tx, id)?;
            Ok((changed, changed.then_some(super::Change::Devices)))
        })
    }

    pub fn refresh(&mut self, token: &str, now: i64) -> Result<Refresh> {
        self.write(|tx| {
            let found = tx
                .query_row(
                    "SELECT d.device_id, d.generation - h.generation, d.issued_at, d.rotation_nonce
                 FROM refresh_hashes h JOIN paired_devices d USING (device_id)
                 WHERE h.digest = ?1 AND NOT d.revoked AND d.issued_at > ?2",
                    params![digest(token), now - REFRESH_TTL_SECS],
                    |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, i64>(1)?,
                            row.get::<_, i64>(2)?,
                            row.get::<_, Option<Vec<u8>>>(3)?,
                        ))
                    },
                )
                .optional()?;
            let Some((id, age, issued_at, nonce)) = found else {
                return Ok((Refresh::Rejected, None));
            };
            let outcome = match age {
                0 => {
                    let nonce = random::<32>()?;
                    tx.execute(
                        "UPDATE paired_devices SET generation = generation + 1,
                     issued_at = ?1, rotation_nonce = ?2 WHERE device_id = ?3",
                        params![now, nonce, id],
                    )?;
                    let pair = Credentials::rotated(id, token, &nonce, now);
                    pair.persist_hashes(tx, now)?;
                    Refresh::Issued(pair)
                }
                1 if (issued_at..issued_at + RETRY_WINDOW).contains(&now) => {
                    let nonce = nonce.context("缺少设备轮换 nonce")?;
                    Refresh::Issued(Credentials::rotated(id, token, &nonce, issued_at))
                }
                _ => {
                    revoke(tx, &id)?;
                    Refresh::Revoked(id)
                }
            };
            let change = matches!(outcome, Refresh::Revoked(_)).then_some(super::Change::Devices);
            Ok((outcome, change))
        })
    }
}

fn revoke(tx: &Transaction<'_>, id: &str) -> Result<bool> {
    let changed = tx.execute(
        "UPDATE paired_devices SET revoked = 1 WHERE device_id = ?1 AND NOT revoked",
        [id],
    )?;
    if changed != 0 {
        tx.execute("DELETE FROM access_grants WHERE device_id = ?1", [id])?;
        tx.execute("DELETE FROM refresh_hashes WHERE device_id = ?1", [id])?;
    }
    Ok(changed != 0)
}

fn replace_workspaces(tx: &Transaction<'_>, roots: &[PathBuf]) -> Result<()> {
    let mut stmt = tx.prepare("SELECT root FROM workspaces")?;
    let existing = stmt
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for root in existing {
        if !roots.iter().any(|path| path == Path::new(&root)) {
            tx.execute("DELETE FROM workspaces WHERE root = ?1", [root])?;
        }
    }
    for root in roots {
        tx.execute(
            "INSERT INTO workspaces (workspace_id, root) VALUES (?1, ?2)
             ON CONFLICT (root) DO NOTHING",
            params![
                hex::encode(random::<16>()?),
                root.to_str().context("工作区路径不是 UTF-8")?
            ],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
