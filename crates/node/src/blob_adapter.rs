//! 宿主展示快照库临时 `Blob` 租约旁路适配器（实现控制面 `ports::blob::BlobLeasePort`）。
//!
//! 隔离 `Node 控制面` 与 `auriga-transcript-store` 的依赖边界：
//! 控制面仅通过 `BlobLeasePort` 发起暂存、原子认领转正与清理操作，
//! 宿主侧将 `TranscriptStore` 的结构化存储错误统一映射为稳定协议错误分类。

use std::fmt;
use std::sync::Arc;

use crate::ports::blob::{BlobLeasePort, InputClaim, LeaseOwner, StagedBlobInfo};
use auriga_protocol::ContractErrorCategory;
use auriga_transcript_store::{LeaseScope, StoredBlobMeta, TranscriptError, TranscriptStore};

/// 将 [`TranscriptStore`] 适配为控制面 [`BlobLeasePort`] 的宿主桥接实现。
#[derive(Clone)]
pub struct HostBlobLeaseAdapter {
    store: Option<Arc<TranscriptStore>>,
    group: Option<LeaseScope>,
    #[cfg(feature = "test-support")]
    observed: std::sync::OnceLock<tokio::sync::mpsc::Sender<ClaimObservation>>,
}

impl fmt::Debug for HostBlobLeaseAdapter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut state = f.debug_struct("HostBlobLeaseAdapter");
        state.field("available", &self.store.is_some());
        #[cfg(feature = "test-support")]
        state.field("observed", &self.observed.get().is_some());
        state.finish_non_exhaustive()
    }
}

impl HostBlobLeaseAdapter {
    /// 基于已打开的 [`TranscriptStore`] 构造临时 `Blob` 租约适配器。
    #[must_use]
    pub const fn new(store: Arc<TranscriptStore>) -> Self {
        Self {
            store: Some(store),
            group: None,
            #[cfg(feature = "test-support")]
            observed: std::sync::OnceLock::new(),
        }
    }

    /// 构造降级不可用适配器（当 `transcript.db` 启动期损坏不可用时使用）。
    #[must_use]
    pub const fn unavailable() -> Self {
        Self {
            store: None,
            group: None,
            #[cfg(feature = "test-support")]
            observed: std::sync::OnceLock::new(),
        }
    }
}

/// 仅供测试观测当前宿主的桥接任务，不携带身份、文件或输入。
#[cfg(feature = "test-support")]
pub struct ClaimObservation(InputClaim);

#[cfg(feature = "test-support")]
impl ClaimObservation {
    #[must_use]
    pub fn withdraw(&self) -> bool {
        self.0.withdraw()
    }

    #[must_use]
    pub fn decision(&self) -> Option<bool> {
        self.0.decision.get().copied()
    }
}

#[cfg(feature = "test-support")]
impl HostBlobLeaseAdapter {
    #[must_use]
    pub fn observe_submission(&self) -> Option<tokio::sync::mpsc::Receiver<ClaimObservation>> {
        let (sender, receiver) = tokio::sync::mpsc::channel(8);
        self.observed.set(sender).ok()?;
        Some(receiver)
    }
}

impl BlobLeasePort for HostBlobLeaseAdapter {
    fn for_lease_group(
        self: Arc<Self>,
        owner: &LeaseOwner,
    ) -> Result<Arc<dyn BlobLeasePort>, ContractErrorCategory> {
        let group = LeaseScope::new(Arc::clone(&owner.end), owner.inherits_untagged);
        Ok(Arc::new(Self {
            group: Some(group),
            ..(*self).clone()
        }))
    }

    #[cfg(feature = "test-support")]
    fn input_submitted_for_test(&self, permit: &InputClaim) {
        if let Some(observer) = self.observed.get() {
            let _ = observer.try_send(ClaimObservation(permit.clone()));
        }
    }

    fn read_range(
        &self,
        owner: &str,
        id: &str,
        range: Option<&str>,
    ) -> Result<auriga_protocol::sideband::BlobReadOutcome, ContractErrorCategory> {
        use auriga_protocol::sideband::BlobReadOutcome;
        let store = self
            .store
            .as_ref()
            .ok_or(ContractErrorCategory::InternalUnavailable)?;
        if auriga_transcript_store::validate_blob_id(id).is_err() {
            return Ok(BlobReadOutcome::InvalidId);
        }
        let permits = || {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .ok()
                .and_then(|t| i64::try_from(t.as_millis()).ok())
                .ok_or(ContractErrorCategory::InternalUnavailable)?;
            store
                .permits_sideband(id, owner, now)
                .map_err(|e| map_transcript_error(&e))
        };
        if !permits()? {
            return Ok(BlobReadOutcome::NotFound);
        }
        let result = crate::blob_read::read_verified_range(store.blobs_dir(), id, range)
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        if !permits()? {
            return Ok(BlobReadOutcome::NotFound);
        }
        Ok(result)
    }

    fn stage_ephemeral_blob(
        &self,
        blob_id: &str,
        owner_client_id: &str,
        media_type: &str,
        bytes: &[u8],
        expires_at_ms: i64,
    ) -> Result<StagedBlobInfo, ContractErrorCategory> {
        let Some(store) = &self.store else {
            return Err(ContractErrorCategory::InternalUnavailable);
        };
        store
            .stage_ephemeral_blob_scoped(
                blob_id,
                owner_client_id,
                media_type,
                bytes,
                expires_at_ms,
                self.group.clone(),
            )
            .map(map_blob_meta)
            .map_err(|err| map_transcript_error(&err))
    }

    #[cfg(any(test, feature = "test-support"))]
    fn claim_for_session(
        &self,
        blob_ids: &[String],
        root_session_id: &str,
        owner_client_id: &str,
        now_ms: i64,
    ) -> Result<Vec<StagedBlobInfo>, ContractErrorCategory> {
        let Some(store) = &self.store else {
            return if blob_ids.is_empty() {
                Ok(Vec::new())
            } else {
                Err(ContractErrorCategory::InternalUnavailable)
            };
        };
        store
            .claim_for_session_scoped(
                blob_ids,
                root_session_id,
                owner_client_id,
                now_ms,
                self.group.clone(),
            )
            .map(|items| items.into_iter().map(map_blob_meta).collect())
            .map_err(|err| map_transcript_error(&err))
    }

    fn claim_for_input(
        &self,
        blob_ids: &[String],
        root_session_id: &str,
        owner_client_id: &str,
        permit: InputClaim,
    ) -> Result<Vec<StagedBlobInfo>, ContractErrorCategory> {
        let store = self
            .store
            .as_ref()
            .ok_or(ContractErrorCategory::InternalUnavailable)?;
        store
            .claim_for_input_scoped(
                blob_ids,
                root_session_id,
                owner_client_id,
                permit.deadline,
                permit.decision,
                self.group.clone(),
            )
            .map_err(|err| map_transcript_error(&err))?
            .map(|items| items.into_iter().map(map_blob_meta).collect())
            .ok_or(ContractErrorCategory::InternalUnavailable)
    }

    fn release_ephemeral(
        &self,
        blob_id: &str,
        owner_client_id: &str,
    ) -> Result<(), ContractErrorCategory> {
        let Some(store) = &self.store else {
            return Err(ContractErrorCategory::InternalUnavailable);
        };
        store
            .release_ephemeral_scoped(blob_id, owner_client_id, self.group.clone())
            .map_err(|err| map_transcript_error(&err))
    }

    fn release_owner_leases(&self, owner_client_id: &str) -> Result<usize, ContractErrorCategory> {
        let Some(store) = &self.store else {
            return Ok(0);
        };
        store
            .release_owner_leases_scoped(owner_client_id, self.group.clone())
            .map_err(|err| map_transcript_error(&err))
    }

    fn purge_expired(&self, now_ms: i64) -> Result<usize, ContractErrorCategory> {
        let Some(store) = &self.store else {
            return Ok(0);
        };
        store
            .purge_expired_ephemeral_blobs(now_ms)
            .map_err(|err| map_transcript_error(&err))
    }

    fn put_session_readonly_blob(
        &self,
        blob_id: &str,
        root_session_id: &str,
        media_type: &str,
        bytes: &[u8],
    ) -> Result<StagedBlobInfo, ContractErrorCategory> {
        let Some(store) = &self.store else {
            return Err(ContractErrorCategory::InternalUnavailable);
        };
        store
            .put_session_readonly_blob(blob_id, root_session_id, media_type, bytes)
            .map(map_blob_meta)
            .map_err(|err| map_transcript_error(&err))
    }
}

fn map_blob_meta(meta: StoredBlobMeta) -> StagedBlobInfo {
    StagedBlobInfo {
        blob_id: meta.blob_id,
        owner_client_id: meta.owner_client_id.unwrap_or_default(),
        media_type: meta.media_type,
        byte_len: meta.byte_len,
        sha256_hex: meta.sha256_hex,
        is_ephemeral: meta.is_ephemeral,
        expires_at_ms: meta.expires_at_ms,
        root_session_id: meta.root_session_id,
    }
}

const fn map_transcript_error(err: &TranscriptError) -> ContractErrorCategory {
    match err {
        TranscriptError::InvalidBlobId
        | TranscriptError::BlobNotFound
        | TranscriptError::PayloadTooLarge { .. }
        | TranscriptError::BlobConflict { .. }
        | TranscriptError::BlobLeaseError { .. }
        | TranscriptError::InvalidArgument { .. } => ContractErrorCategory::InvalidRequest,
        TranscriptError::IncompatibleNewerSchema { .. }
        | TranscriptError::CorruptDatabase { .. }
        | TranscriptError::BlobIntegrityFailed
        | TranscriptError::DrainIncomplete { .. }
        | TranscriptError::StoreClosed
        | TranscriptError::Sqlite { .. }
        | TranscriptError::Io { .. }
        | TranscriptError::Platform { .. } => ContractErrorCategory::InternalUnavailable,
    }
}
