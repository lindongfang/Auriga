//! 临时上行 `Blob` 租约旁路窄端口（依赖反转边界）。
//!
//! `Node 控制面` 仅通过本模块抽象端口校验与转正临时附件，不直接依赖 `auriga-transcript-store`：
//! - 生产环境由顶层 `auriga-node` 适配 `TranscriptStore` 注入；
//! - 控制面单元与并发测试使用零磁盘 I/O 的 [`InMemoryBlobLeasePort`] 或 [`NoopBlobLeasePort`]。

#[cfg(test)]
#[path = "../tests/blob_claim.rs"]
mod blob_claim;

#[cfg(test)]
use std::collections::{HashMap, HashSet};
#[cfg(test)]
use std::sync::Mutex;

use std::sync::{Arc, OnceLock};
use std::time::Instant;

use auriga_protocol::ContractErrorCategory;
#[cfg(test)]
use sha2::{Digest, Sha256};

/// 默认单附件字节硬上限（`16 MiB`，与 `auriga-transcript-store` 一致）。
#[cfg(test)]
pub const DEFAULT_PORT_MAX_EPHEMERAL_BLOB_BYTES: usize =
    auriga_protocol::sideband::DEFAULT_MAX_EPHEMERAL_BLOB_BYTES;

pub use auriga_protocol::sideband::StagedBlobInfo;

/// 单次非空认领的提交资格。执行体只能撤销，只有完成整批校验的写方能提交。
/// 决定只写一次，未决定、撤销和不可撤销的提交分别对应 None、false 和 true。
#[derive(Clone)]
pub struct InputClaim {
    pub(crate) deadline: Instant,
    pub(crate) decision: Arc<OnceLock<bool>>,
}

impl InputClaim {
    pub(crate) fn until(deadline: Instant) -> Self {
        Self {
            deadline,
            decision: Arc::default(),
        }
    }

    pub(crate) fn pending(&self) -> bool {
        self.decision.get().is_none() && Instant::now() < self.deadline
    }

    pub(crate) fn withdraw(&self) -> bool {
        !*self.decision.get_or_init(|| false)
    }

    /// 仅供在锁内完成整批核验、即将改变归属的端口调用一次。落盘适配器交由写线程裁决。
    #[must_use]
    #[cfg(any(test, feature = "test-support"))]
    pub fn try_commit(&self) -> bool {
        let mut won = false;
        self.decision.get_or_init(|| {
            won = Instant::now() < self.deadline;
            won
        });
        won
    }
}

/// 操作发起时的临时附件归属。连接组不参与授权、幂等或持久化。
#[derive(Clone)]
pub struct LeaseOwner {
    pub(crate) client_id: String,
    pub(crate) end: Arc<OnceLock<()>>,
    pub(crate) inherits_untagged: bool,
}

impl LeaseOwner {
    pub(crate) fn bind(
        &self,
        port: &Arc<dyn BlobLeasePort>,
    ) -> Result<Arc<dyn BlobLeasePort>, ContractErrorCategory> {
        Arc::clone(port).for_lease_group(self)
    }
}

#[cfg(any(test, feature = "test-support"))]
impl From<String> for LeaseOwner {
    fn from(client_id: String) -> Self {
        Self {
            client_id,
            end: Arc::default(),
            inherits_untagged: true,
        }
    }
}

/// 控制面访问临时 `Blob` 租约的依赖反转窄端口。
pub trait BlobLeasePort: Send + Sync {
    /// 将后续临时操作限定在原组。未实现分组隔离的端口不可退回按主体操作。
    ///
    /// # Errors
    /// 不支持隔离时返回不可用。
    fn for_lease_group(
        self: Arc<Self>,
        _owner: &LeaseOwner,
    ) -> Result<Arc<dyn BlobLeasePort>, ContractErrorCategory> {
        Err(ContractErrorCategory::InternalUnavailable)
    }

    #[cfg(feature = "test-support")]
    fn input_submitted_for_test(&self, _permit: &InputClaim) {}

    /// 仅由已核验读权限的服务调用。
    /// # Errors
    /// 无授权时拒绝，未装配端口时返回不可用。
    fn read_range(
        &self,
        _owner: &str,
        _id: &str,
        _range: Option<&str>,
    ) -> Result<auriga_protocol::sideband::BlobReadOutcome, ContractErrorCategory> {
        Err(ContractErrorCategory::InternalUnavailable)
    }

    /// 暂存归属于指定权威客户端的临时附件（执行标识格式、单附件字节上限与防覆写冲突拦截）。
    ///
    /// # Errors
    ///
    /// 参数非法、超限或碰撞已有 `blob_id` 返回 [`ContractErrorCategory::InvalidRequest`]，
    /// 底层存储不可用返回 [`ContractErrorCategory::InternalUnavailable`]。
    fn stage_ephemeral_blob(
        &self,
        blob_id: &str,
        owner_client_id: &str,
        media_type: &str,
        bytes: &[u8],
        expires_at_ms: i64,
    ) -> Result<StagedBlobInfo, ContractErrorCategory>;

    // 旧显式时间的端口只由测试与 test-support 调用。实际输入始终走受控认领。
    #[cfg(any(test, feature = "test-support"))]
    /// 在单一原子事务内校验并认领一组临时 `Blob` 转正为目标根会话持久附件。
    ///
    /// 任一附件不存在、非临时态、归属不匹配或已过期均整批回滚拒绝。
    ///
    /// # Errors
    ///
    /// 校验失败返回 [`ContractErrorCategory::InvalidRequest`]，存储不可用返回 [`ContractErrorCategory::InternalUnavailable`]。
    fn claim_for_session(
        &self,
        blob_ids: &[String],
        root_session_id: &str,
        owner_client_id: &str,
        now_ms: i64,
    ) -> Result<Vec<StagedBlobInfo>, ContractErrorCategory>;

    /// 执行体提交输入专用。写方在事务内按当时租期复核，紧邻提交争取本批资格。
    /// 旧端口不能保证超时撤销时拒绝非空批，禁止改用显式时间入口。
    ///
    /// # Errors
    ///
    /// 租约不合法返回 `InvalidRequest`，撤销或存储不可用返回 `InternalUnavailable`。
    fn claim_for_input(
        &self,
        blob_ids: &[String],
        _root_session_id: &str,
        _owner_client_id: &str,
        _permit: InputClaim,
    ) -> Result<Vec<StagedBlobInfo>, ContractErrorCategory> {
        if blob_ids.is_empty() {
            Ok(Vec::new())
        } else {
            Err(ContractErrorCategory::InternalUnavailable)
        }
    }

    /// 显式释放归属于指定客户端的未转正临时 `Blob`（不存在或已释放幂等成功；已转正或越权拒绝）。
    ///
    /// # Errors
    ///
    /// 非法标识、越权或尝试释放已转正持久 `Blob` 返回 [`ContractErrorCategory::InvalidRequest`]。
    fn release_ephemeral(
        &self,
        blob_id: &str,
        owner_client_id: &str,
    ) -> Result<(), ContractErrorCategory>;

    /// 按连接归零清理指定主体在本组未转正的临时 `Blob`（绝不误删已转正持久附件）。
    ///
    /// # Errors
    ///
    /// 参数非法或底层不可用时返回对应 [`ContractErrorCategory`]。
    fn release_owner_leases(&self, owner_client_id: &str) -> Result<usize, ContractErrorCategory>;

    /// 清理截至 `now_ms` 已过期的孤儿临时 `Blob`。
    ///
    /// # Errors
    ///
    /// 底层存储不可用时返回 [`ContractErrorCategory::InternalUnavailable`]。
    fn purge_expired(&self, now_ms: i64) -> Result<usize, ContractErrorCategory>;

    /// 将控制面生成的受管只读 Diff Blob（`df-*` 共享 CAS + `session_blob_refs` 绑定）原子持久化。
    ///
    /// # Errors
    ///
    /// 标识不合法、临时租约碰撞返回 [`ContractErrorCategory::InvalidRequest`]，存储不可用返回 [`ContractErrorCategory::InternalUnavailable`]。
    fn put_session_readonly_blob(
        &self,
        blob_id: &str,
        root_session_id: &str,
        media_type: &str,
        bytes: &[u8],
    ) -> Result<StagedBlobInfo, ContractErrorCategory>;
}

/// 严格校验 `blob_id`（仅允许 `16..=64` 位 ASCII 小写字母、数字与连字符 `-`）。
fn is_valid_blob_id(blob_id: &str) -> bool {
    let bytes = blob_id.as_bytes();
    (16..=64).contains(&bytes.len())
        && bytes
            .iter()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-'))
}

/// 零磁盘空操作默认实现（用于未启用附件旁路的隔离单测）。
///
/// 安全失败关闭：当提交非空 `attachment_blob_ids` 时拒绝认领，防止在无租约存储时放行未知附件。
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopBlobLeasePort;

impl BlobLeasePort for NoopBlobLeasePort {
    fn for_lease_group(
        self: Arc<Self>,
        _: &LeaseOwner,
    ) -> Result<Arc<dyn BlobLeasePort>, ContractErrorCategory> {
        Ok(self)
    }

    fn stage_ephemeral_blob(
        &self,
        _blob_id: &str,
        _owner_client_id: &str,
        _media_type: &str,
        _bytes: &[u8],
        _expires_at_ms: i64,
    ) -> Result<StagedBlobInfo, ContractErrorCategory> {
        Err(ContractErrorCategory::InternalUnavailable)
    }

    #[cfg(any(test, feature = "test-support"))]
    fn claim_for_session(
        &self,
        blob_ids: &[String],
        _root_session_id: &str,
        _owner_client_id: &str,
        _now_ms: i64,
    ) -> Result<Vec<StagedBlobInfo>, ContractErrorCategory> {
        if blob_ids.is_empty() {
            Ok(Vec::new())
        } else {
            Err(ContractErrorCategory::InvalidRequest)
        }
    }

    fn release_ephemeral(
        &self,
        blob_id: &str,
        _owner_client_id: &str,
    ) -> Result<(), ContractErrorCategory> {
        if is_valid_blob_id(blob_id) {
            Ok(())
        } else {
            Err(ContractErrorCategory::InvalidRequest)
        }
    }

    fn release_owner_leases(&self, _owner_client_id: &str) -> Result<usize, ContractErrorCategory> {
        Ok(0)
    }

    fn purge_expired(&self, _now_ms: i64) -> Result<usize, ContractErrorCategory> {
        Ok(0)
    }

    fn put_session_readonly_blob(
        &self,
        _blob_id: &str,
        _root_session_id: &str,
        _media_type: &str,
        _bytes: &[u8],
    ) -> Result<StagedBlobInfo, ContractErrorCategory> {
        Err(ContractErrorCategory::InternalUnavailable)
    }
}

/// 纯内存 [`BlobLeasePort`] 参考实现（供控制面单元与并发测试使用）。
#[derive(Clone, Debug)]
#[cfg(test)]
pub struct InMemoryBlobLeasePort {
    max_bytes: usize,
    entries: Arc<Mutex<HashMap<String, MemoryBlob>>>,
    group: Option<Arc<OnceLock<()>>>,
    inherits_untagged: bool,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg(test)]
struct MemoryBlob {
    info: StagedBlobInfo,
    group: Option<Arc<OnceLock<()>>>,
}

#[cfg(test)]
impl Default for InMemoryBlobLeasePort {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
impl InMemoryBlobLeasePort {
    /// 以默认 `16 MiB` 单附件上限构造纯内存租约端口。
    #[must_use]
    pub fn new() -> Self {
        Self::with_max_bytes(DEFAULT_PORT_MAX_EPHEMERAL_BLOB_BYTES)
    }

    /// 以指定单附件字节上限构造纯内存租约端口。
    #[must_use]
    pub fn with_max_bytes(max_bytes: usize) -> Self {
        Self {
            max_bytes,
            entries: Arc::default(),
            group: None,
            inherits_untagged: true,
        }
    }

    fn owns(&self, blob: &MemoryBlob, owner: &str) -> bool {
        blob.info.is_ephemeral
            && blob.info.owner_client_id == owner
            && match &blob.group {
                Some(tag) => self
                    .group
                    .as_ref()
                    .is_some_and(|target| Arc::ptr_eq(target, tag)),
                None => self.inherits_untagged,
            }
    }

    /// 只读查询某 `Blob` 当前状态（供单测断言转正/释放结果）。
    #[must_use]
    pub fn get_blob(&self, blob_id: &str) -> Option<StagedBlobInfo> {
        self.entries
            .lock()
            .ok()
            .and_then(|g| g.get(blob_id).map(|item| item.info.clone()))
    }

    fn claim_checked(
        &self,
        blob_ids: &[String],
        root_session_id: &str,
        owner_client_id: &str,
        clock: impl Fn() -> Result<i64, ContractErrorCategory>,
        commit: impl FnOnce() -> bool,
    ) -> Result<Vec<StagedBlobInfo>, ContractErrorCategory> {
        if root_session_id.trim().is_empty() || owner_client_id.trim().is_empty() {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        if blob_ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut unique = Vec::with_capacity(blob_ids.len());
        let mut seen = HashSet::with_capacity(blob_ids.len());
        for id in blob_ids {
            if !is_valid_blob_id(id) {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            if seen.insert(id.clone()) {
                unique.push(id.clone());
            }
        }

        let mut guard = self
            .entries
            .lock()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        let now_ms = clock()?;
        let mut first_expiry = i64::MAX;
        for id in &unique {
            let Some(entry) = guard.get(id) else {
                return Err(ContractErrorCategory::InvalidRequest);
            };
            if !self.owns(entry, owner_client_id) {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            let expiry = entry
                .info
                .expires_at_ms
                .filter(|t| *t > now_ms)
                .ok_or(ContractErrorCategory::InvalidRequest)?;
            first_expiry = first_expiry.min(expiry);
        }
        if first_expiry <= clock()? {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        if !commit() {
            return Err(ContractErrorCategory::InternalUnavailable);
        }

        let mut out = Vec::with_capacity(unique.len());
        for id in unique {
            if let Some(entry) = guard.get_mut(&id) {
                entry.group = None;
                let entry = &mut entry.info;
                entry.is_ephemeral = false;
                entry.expires_at_ms = None;
                entry.root_session_id = Some(root_session_id.to_owned());
                out.push(entry.clone());
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
impl BlobLeasePort for InMemoryBlobLeasePort {
    fn for_lease_group(
        self: Arc<Self>,
        owner: &LeaseOwner,
    ) -> Result<Arc<dyn BlobLeasePort>, ContractErrorCategory> {
        Ok(Arc::new(Self {
            group: Some(Arc::clone(&owner.end)),
            inherits_untagged: owner.inherits_untagged,
            ..(*self).clone()
        }))
    }

    fn stage_ephemeral_blob(
        &self,
        blob_id: &str,
        owner_client_id: &str,
        media_type: &str,
        bytes: &[u8],
        expires_at_ms: i64,
    ) -> Result<StagedBlobInfo, ContractErrorCategory> {
        if !is_valid_blob_id(blob_id)
            || owner_client_id.trim().is_empty()
            || media_type.trim().is_empty()
            || bytes.len() > self.max_bytes
        {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let mut hasher = Sha256::new();
        hasher.update(bytes);
        let sha256_hex = format!("{:x}", hasher.finalize());
        let byte_len =
            u64::try_from(bytes.len()).map_err(|_| ContractErrorCategory::InvalidRequest)?;

        let mut guard = self
            .entries
            .lock()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        if self.group.as_ref().is_some_and(|end| end.get().is_some()) || guard.contains_key(blob_id)
        {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let info = StagedBlobInfo {
            blob_id: blob_id.to_owned(),
            owner_client_id: owner_client_id.to_owned(),
            media_type: media_type.to_owned(),
            byte_len,
            sha256_hex,
            is_ephemeral: true,
            expires_at_ms: Some(expires_at_ms),
            root_session_id: None,
        };
        guard.insert(
            blob_id.to_owned(),
            MemoryBlob {
                info: info.clone(),
                group: self.group.clone(),
            },
        );
        Ok(info)
    }

    fn claim_for_session(
        &self,
        blob_ids: &[String],
        root_session_id: &str,
        owner_client_id: &str,
        now_ms: i64,
    ) -> Result<Vec<StagedBlobInfo>, ContractErrorCategory> {
        self.claim_checked(
            blob_ids,
            root_session_id,
            owner_client_id,
            || Ok(now_ms),
            || true,
        )
    }

    fn claim_for_input(
        &self,
        blob_ids: &[String],
        root_session_id: &str,
        owner_client_id: &str,
        permit: InputClaim,
    ) -> Result<Vec<StagedBlobInfo>, ContractErrorCategory> {
        self.claim_checked(
            blob_ids,
            root_session_id,
            owner_client_id,
            || {
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .ok()
                    .and_then(|d| i64::try_from(d.as_millis()).ok())
                    .ok_or(ContractErrorCategory::InternalUnavailable)
            },
            || permit.try_commit(),
        )
    }

    fn release_ephemeral(
        &self,
        blob_id: &str,
        owner_client_id: &str,
    ) -> Result<(), ContractErrorCategory> {
        if !is_valid_blob_id(blob_id) || owner_client_id.trim().is_empty() {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let mut guard = self
            .entries
            .lock()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        let Some(existing) = guard.get(blob_id) else {
            return Ok(());
        };
        if !self.owns(existing, owner_client_id) {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        guard.remove(blob_id);
        Ok(())
    }

    fn release_owner_leases(&self, owner_client_id: &str) -> Result<usize, ContractErrorCategory> {
        if owner_client_id.trim().is_empty() {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let mut guard = self
            .entries
            .lock()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        let before = guard.len();
        guard.retain(|_, item| !self.owns(item, owner_client_id));
        Ok(before.saturating_sub(guard.len()))
    }

    fn purge_expired(&self, now_ms: i64) -> Result<usize, ContractErrorCategory> {
        let mut guard = self
            .entries
            .lock()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        let before = guard.len();
        guard.retain(|_, item| {
            let info = &item.info;
            !(info.is_ephemeral && info.expires_at_ms.is_some_and(|exp| exp <= now_ms))
        });
        Ok(before.saturating_sub(guard.len()))
    }

    fn put_session_readonly_blob(
        &self,
        blob_id: &str,
        root_session_id: &str,
        media_type: &str,
        bytes: &[u8],
    ) -> Result<StagedBlobInfo, ContractErrorCategory> {
        if !is_valid_blob_id(blob_id)
            || !blob_id.starts_with("df-")
            || root_session_id.trim().is_empty()
            || media_type.trim().is_empty()
        {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let mut hasher = Sha256::new();
        hasher.update(bytes);
        let sha256_hex = format!("{:x}", hasher.finalize());
        let byte_len = u64::try_from(bytes.len()).unwrap_or(u64::MAX);

        let mut guard = self
            .entries
            .lock()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        if let Some(existing) = guard.get(blob_id) {
            let existing = &existing.info;
            if existing.is_ephemeral
                || existing.sha256_hex != sha256_hex
                || existing.byte_len != byte_len
            {
                return Err(ContractErrorCategory::InvalidRequest);
            }
            return Ok(existing.clone());
        }
        let info = StagedBlobInfo {
            blob_id: blob_id.to_owned(),
            owner_client_id: String::new(),
            media_type: media_type.to_owned(),
            byte_len,
            sha256_hex,
            is_ephemeral: false,
            expires_at_ms: None,
            root_session_id: None,
        };
        guard.insert(
            blob_id.to_owned(),
            MemoryBlob {
                info: info.clone(),
                group: None,
            },
        );
        Ok(info)
    }
}
