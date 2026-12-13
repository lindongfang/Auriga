//! 临时上行 `Blob` 租约旁路窄端口（依赖反转边界）。
//!
//! `auriga-control-plane` 仅通过本模块抽象端口校验与转正临时附件，不直接依赖 `auriga-transcript-store`：
//! - 生产环境由顶层 `auriga-host` 适配 `TranscriptStore` 注入；
//! - 控制面单元与并发测试使用零磁盘 I/O 的 [`InMemoryBlobLeasePort`] 或 [`NoopBlobLeasePort`]。

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use auriga_protocol::ContractErrorCategory;
use sha2::{Digest, Sha256};

/// 默认单附件字节硬上限（`16 MiB`，与 `auriga-transcript-store` 一致）。
pub const DEFAULT_PORT_MAX_EPHEMERAL_BLOB_BYTES: usize = 16 * 1024 * 1024;

/// 暂存或已转正的 `Blob` 脱敏元数据摘要。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StagedBlobInfo {
    /// 合法 `Blob` 标识。
    pub blob_id: String,
    /// 暂存归属的权威客户端标识。
    pub owner_client_id: String,
    /// 媒体类型。
    pub media_type: String,
    /// 字节长度。
    pub byte_len: u64,
    /// SHA-256 十六进制摘要。
    pub sha256_hex: String,
    /// 是否仍处于未转正临时态。
    pub is_ephemeral: bool,
    /// 过期时间戳（Unix 毫秒，已转正时为 `None`）。
    pub expires_at_ms: Option<i64>,
    /// 绑定转正后的根主会话标识（未转正时为 `None`）。
    pub root_session_id: Option<String>,
}

/// 控制面访问临时 `Blob` 租约的依赖反转窄端口。
pub trait BlobLeasePort: Send + Sync {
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

    /// 按连接归零清理某权威客户端全部未转正临时 `Blob`（绝不误删已转正持久附件）。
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
#[derive(Debug)]
pub struct InMemoryBlobLeasePort {
    max_bytes: usize,
    entries: Mutex<HashMap<String, StagedBlobInfo>>,
}

impl Default for InMemoryBlobLeasePort {
    fn default() -> Self {
        Self::new()
    }
}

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
            entries: Mutex::new(HashMap::new()),
        }
    }

    /// 只读查询某 `Blob` 当前状态（供单测断言转正/释放结果）。
    #[must_use]
    pub fn get_blob(&self, blob_id: &str) -> Option<StagedBlobInfo> {
        self.entries
            .lock()
            .ok()
            .and_then(|g| g.get(blob_id).cloned())
    }
}

impl BlobLeasePort for InMemoryBlobLeasePort {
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
        if guard.contains_key(blob_id) {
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
        guard.insert(blob_id.to_owned(), info.clone());
        Ok(info)
    }

    fn claim_for_session(
        &self,
        blob_ids: &[String],
        root_session_id: &str,
        owner_client_id: &str,
        now_ms: i64,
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
        for id in &unique {
            let Some(entry) = guard.get(id) else {
                return Err(ContractErrorCategory::InvalidRequest);
            };
            if !entry.is_ephemeral
                || entry.owner_client_id != owner_client_id
                || entry.expires_at_ms.is_none_or(|exp| exp <= now_ms)
            {
                return Err(ContractErrorCategory::InvalidRequest);
            }
        }

        let mut out = Vec::with_capacity(unique.len());
        for id in unique {
            if let Some(entry) = guard.get_mut(&id) {
                entry.is_ephemeral = false;
                entry.expires_at_ms = None;
                entry.root_session_id = Some(root_session_id.to_owned());
                out.push(entry.clone());
            }
        }
        Ok(out)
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
        if !existing.is_ephemeral || existing.owner_client_id != owner_client_id {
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
        guard.retain(|_, info| !(info.is_ephemeral && info.owner_client_id == owner_client_id));
        Ok(before.saturating_sub(guard.len()))
    }

    fn purge_expired(&self, now_ms: i64) -> Result<usize, ContractErrorCategory> {
        let mut guard = self
            .entries
            .lock()
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        let before = guard.len();
        guard.retain(|_, info| {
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
        guard.insert(blob_id.to_owned(), info.clone());
        Ok(info)
    }
}
