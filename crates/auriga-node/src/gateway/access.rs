use super::origin::Origins;
use crate::kernel::store::{AccessStore, Credentials, Grant, Refresh};
use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::{sync::broadcast, time::Instant};

const PAIR_SECONDS: u64 = 180;
const TICKET_SECONDS: u64 = 45;

#[derive(Debug)]
pub(super) enum Error {
    Rejected(StatusCode),
    Internal(anyhow::Error),
}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        match self {
            Self::Rejected(code) => code.into_response(),
            Self::Internal(error) => {
                eprintln!("节点操作失败：{error}");
                StatusCode::INTERNAL_SERVER_ERROR.into_response()
            }
        }
    }
}

impl From<anyhow::Error> for Error {
    fn from(value: anyhow::Error) -> Self {
        if value.is::<crate::kernel::store::direct::Conflict>() {
            return Self::Rejected(StatusCode::CONFLICT);
        }
        Self::Internal(value)
    }
}

pub(super) type Result<T> = std::result::Result<T, Error>;
pub(super) const DENIED: Error = Error::Rejected(StatusCode::UNAUTHORIZED);
pub(super) const FORBIDDEN: Error = Error::Rejected(StatusCode::FORBIDDEN);
pub(super) const INVALID: Error = Error::Rejected(StatusCode::UNPROCESSABLE_ENTITY);

pub(super) fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock predates 1970")
        .as_secs() as i64
}

pub(super) fn secret<const N: usize>() -> anyhow::Result<String> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| anyhow::anyhow!("系统随机数不可用"))?;
    Ok(hex::encode(bytes))
}

fn digest(key: &str) -> [u8; 32] {
    Sha256::digest(key.as_bytes()).into()
}

struct Ticket {
    created: Instant,
    grant: Grant,
}

pub(super) struct Access {
    pub db: AccessStore,
    pub gates: HashMap<String, std::sync::Weak<Mutex<()>>>,
    pub active: HashMap<String, (i64, auriga_harness::GuardedPlugin)>,
    pairing: Option<([u8; 32], Instant)>,
    tickets: HashMap<[u8; 32], Ticket>,
    revoked: broadcast::Sender<String>,
}

impl Access {
    pub fn new_pairing(&mut self) -> Result<String> {
        let code = secret::<16>()?;
        self.pairing = Some((digest(&code), Instant::now()));
        Ok(code)
    }

    pub fn pair(&mut self, code: &str, name: &str) -> Result<Credentials> {
        let Some((expected, created)) = self.pairing else {
            return Err(DENIED);
        };
        if created.elapsed().as_secs() >= PAIR_SECONDS || expected != digest(code) {
            return Err(DENIED);
        }
        let issued = self.db.pair(name, now())?;
        self.pairing = None;
        Ok(issued)
    }

    pub fn refresh(&mut self, token: &str) -> Result<Credentials> {
        match self.db.refresh(token, now())? {
            Refresh::Issued(pair) => Ok(pair),
            Refresh::Rejected => Err(DENIED),
            Refresh::Revoked(id) => {
                self.notify_revoked(id);
                Err(DENIED)
            }
        }
    }

    fn notify_revoked(&mut self, id: String) {
        self.tickets
            .retain(|_, ticket| ticket.grant.device_id != id);
        let _ = self.revoked.send(id);
    }

    pub fn revoke(&mut self, id: String) -> Result<bool> {
        if !self.db.revoke(&id)? {
            return Ok(false);
        }
        self.notify_revoked(id);
        Ok(true)
    }

    pub fn authenticate(&self, token: &str) -> Result<Grant> {
        self.db.authenticate(token, now())?.ok_or(DENIED)
    }

    pub fn issue_ticket(&mut self, token: &str) -> Result<String> {
        let grant = self.authenticate(token)?;
        self.tickets
            .retain(|_, t| t.created.elapsed().as_secs() < TICKET_SECONDS);
        if self
            .tickets
            .values()
            .filter(|t| t.grant.device_id == grant.device_id)
            .count()
            >= 32
        {
            return Err(Error::Rejected(StatusCode::TOO_MANY_REQUESTS));
        }
        let key = secret::<32>()?;
        self.tickets.insert(
            digest(&key),
            Ticket {
                created: Instant::now(),
                grant,
            },
        );
        Ok(key)
    }

    pub fn redeem(&mut self, key: &str) -> Result<(Grant, broadcast::Receiver<String>)> {
        let ticket = self.tickets.remove(&digest(key)).ok_or(DENIED)?;
        let now = now();
        if ticket.created.elapsed().as_secs() >= TICKET_SECONDS
            || ticket.grant.expires_at <= now
            || !self.db.active(&ticket.grant.device_id, now)?
        {
            return Err(DENIED);
        }
        Ok((ticket.grant, self.revoked.subscribe()))
    }
}

#[derive(Clone)]
pub(super) struct Node {
    pub node_id: Arc<str>,
    pub origins: Arc<Origins>,
    pub(super) access: Arc<Mutex<Access>>,
    pub(super) direct: Arc<crate::domains::direct::DirectChatDomain>,
    pub(super) policy: Arc<super::DirectPolicy>,
}

impl Node {
    pub fn new(
        db: AccessStore,
        origins: Origins,
        direct: crate::domains::direct::DirectChatDomain,
        policy: super::DirectPolicy,
    ) -> Self {
        Self {
            node_id: db.node_id().into(),
            origins: Arc::new(origins),
            direct: Arc::new(direct),
            policy: Arc::new(policy),
            access: Arc::new(Mutex::new(Access {
                db,
                gates: HashMap::new(),
                active: HashMap::new(),
                pairing: None,
                tickets: HashMap::new(),
                revoked: broadcast::channel(64).0,
            })),
        }
    }

    pub async fn run<T: Send + 'static>(
        &self,
        operation: impl FnOnce(&mut Access) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let access = self.access.clone();
        tokio::task::spawn_blocking(move || {
            let mut access = access.lock().map_err(|_| anyhow::anyhow!("存储已停止"))?;
            operation(&mut access)
        })
        .await
        .map_err(anyhow::Error::from)?
    }
}

#[cfg(test)]
mod tests;
