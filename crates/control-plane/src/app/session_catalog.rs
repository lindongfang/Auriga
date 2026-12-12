//! 同一宿主的会话读令牌具有相同的会话可见集。仅复用两张表的基础数据，
//! 不缓存授权、实时状态、驱动能力或任何客户端的最终响应。
use std::collections::HashMap;
use std::sync::Arc;

use auriga_contract::ContractErrorCategory;
use tokio::sync::Mutex;
use tokio::task::spawn_blocking;

use crate::ports::control_store::{ControlStore, ControlStoreError, SessionRecord};

pub(super) struct SessionCatalog {
    pub sessions: Vec<SessionRecord>,
    pub paths: HashMap<String, String>,
}

type Slot = Mutex<Option<(u64, Arc<SessionCatalog>)>>;

#[derive(Default)]
pub(super) struct SessionCatalogCache {
    active: Slot,
    all: Slot,
}

impl SessionCatalogCache {
    pub async fn read(
        &self,
        store: &Arc<dyn ControlStore>,
        include_archived: bool,
    ) -> Result<Arc<SessionCatalog>, ContractErrorCategory> {
        let slot = if include_archived {
            &self.all
        } else {
            &self.active
        };
        // 等待同筛选的首个读取者后才取版本。写入无需此锁。
        let mut cached = slot.lock().await;
        let revision = store.session_catalog_revision();
        if let Some((version, catalog)) = cached.as_ref()
            && Some(*version) == revision
        {
            return Ok(Arc::clone(catalog));
        }
        *cached = None;
        let reader = Arc::clone(store);
        let catalog = spawn_blocking(move || {
            let sessions = reader.list_sessions(include_archived)?;
            let paths = reader
                .list_workspaces()?
                .into_iter()
                .map(|w| (w.workspace_id, w.canonical_path))
                .collect();
            Ok::<_, ControlStoreError>(Arc::new(SessionCatalog { sessions, paths }))
        })
        .await
        .map_err(|_| ContractErrorCategory::InternalUnavailable)?
        .map_err(|err| ContractErrorCategory::from(&err))?;
        if let Some(version) = revision
            && store.session_catalog_revision() == Some(version)
        {
            *cached = Some((version, Arc::clone(&catalog)));
        }
        Ok(catalog)
    }
}
