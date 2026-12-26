//! 只在同一宿主内移交临时附件。连接登记锁在外，两把锁均不跨写入或 await。
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, Weak};

use super::{ConnectionGrant, ContractErrorCategory, ControlPlaneApp};
use crate::ports::blob::LeaseOwner;

#[derive(Default)]
pub(super) struct LeaseGroups(Mutex<Groups>);

#[derive(Default)]
struct Groups {
    // 旁路先上传时，由在途操作或写线程的临时项持有强引用。到期回收不依赖控制连接。
    current: HashMap<String, (Weak<OnceLock<()>>, bool)>,
    // 首组包含重开时无标记的旧行。清理失败时，后继组仍不可接手这些旧行。
    retiring: HashMap<String, Arc<OnceLock<()>>>,
}

impl LeaseGroups {
    fn capture(&self, client_id: &str) -> LeaseOwner {
        let mut state = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((weak, inherits)) = state.current.get(client_id)
            && let Some(end) = weak.upgrade()
        {
            return LeaseOwner {
                client_id: client_id.to_owned(),
                end,
                inherits_untagged: *inherits,
            };
        }
        state
            .current
            .retain(|_, (weak, _)| weak.strong_count() != 0);
        let owner = LeaseOwner {
            client_id: client_id.to_owned(),
            end: Arc::default(),
            inherits_untagged: !state.retiring.contains_key(client_id),
        };
        state.current.insert(
            owner.client_id.clone(),
            (Arc::downgrade(&owner.end), owner.inherits_untagged),
        );
        owner
    }

    fn seal(&self, owner: &LeaseOwner) {
        let mut state = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if owner.end.set(()).is_err() {
            return;
        }
        state.current.remove(&owner.client_id);
        if owner.inherits_untagged {
            state
                .retiring
                .insert(owner.client_id.clone(), Arc::clone(&owner.end));
        }
    }

    fn cleaned(&self, owner: &LeaseOwner) {
        if owner.inherits_untagged {
            let mut state = self
                .0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if state
                .retiring
                .get(&owner.client_id)
                .is_some_and(|end| Arc::ptr_eq(end, &owner.end))
            {
                state.retiring.remove(&owner.client_id);
            }
        }
    }
}

impl ControlPlaneApp {
    pub(crate) fn lease_owner(&self, grant: &ConnectionGrant) -> LeaseOwner {
        self.lease_groups.capture(grant.client_id())
    }

    /// 仅在最后注销的登记临界区内调用。此后写线程不能再接收本组的新暂存。
    pub(crate) fn seal_leases(&self, owner: &LeaseOwner) {
        self.lease_groups.seal(owner);
    }

    pub(crate) async fn release_owner_leases(
        &self,
        owner: &LeaseOwner,
    ) -> Result<usize, ContractErrorCategory> {
        let port = owner.bind(&self.blob_lease)?;
        let client_id = owner.client_id.clone();
        let freed = tokio::task::spawn_blocking(move || port.release_owner_leases(&client_id))
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)??;
        self.lease_groups.cleaned(owner);
        Ok(freed)
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn watch_local_blob_body(&self) -> std::sync::mpsc::Receiver<()> {
        let (tx, rx) = std::sync::mpsc::channel();
        *self
            .local_body_ready
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(tx);
        rx
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn notify_local_blob_body(&self) {
        if let Some(tx) = self
            .local_body_ready
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
        {
            let _ = tx.send(());
        }
    }

    #[cfg(feature = "test-support")]
    pub(crate) fn claim_for_grant(
        &self,
        grant: &ConnectionGrant,
        ids: &[String],
        sid: &str,
        now_ms: i64,
    ) -> Result<Vec<super::StagedBlobInfo>, ContractErrorCategory> {
        if grant.write_token().is_none() || !self.trust.is_grant_current(grant) {
            return Err(ContractErrorCategory::Unauthorized);
        }
        self.lease_owner(grant)
            .bind(&self.blob_lease)?
            .claim_for_session(ids, sid, grant.client_id(), now_ms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ivl_002_cleanup_acknowledges_only_its_own_group_and_releases_bookkeeping() {
        let groups = LeaseGroups::default();
        let original = groups.capture("same");
        assert!(original.inherits_untagged);
        assert!(Arc::ptr_eq(&groups.capture("same").end, &original.end));
        let other = groups.capture("other");
        assert!(!Arc::ptr_eq(&other.end, &original.end));
        groups.seal(&original);
        // 首次清理未成功时，不论后继组如何反复退出，都不放开无标记的旧行。
        for _ in 0..32 {
            let next = groups.capture("same");
            assert!(!next.inherits_untagged);
            assert!(next.end.get().is_none());
            groups.seal(&next);
            groups.cleaned(&next);
        }
        assert!(other.end.get().is_none());
        groups.cleaned(&original);
        let later = groups.capture("same");
        assert!(later.inherits_untagged);
        groups.seal(&later);
        groups.cleaned(&original);
        assert!(!groups.capture("same").inherits_untagged);
        groups.cleaned(&later);
        groups.seal(&other);
        groups.cleaned(&other);
        let last = groups.capture("last");
        groups.seal(&last);
        groups.cleaned(&last);
        let state = groups.0.lock().unwrap();
        assert!(state.current.is_empty());
        assert!(state.retiring.is_empty());
    }
}
