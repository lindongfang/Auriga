//! 传输无关的单一响应式共享通信入口与跨交错帧索引合并引擎。

use std::collections::{HashMap, VecDeque};
use std::num::NonZeroU64;

use contract::{
    AccessScope, DeltaMergeMode, RemotePeerRole, StreamLaggedNotice, TimelineEventStamp,
    TimelineGeneration,
};

use crate::trust::{
    ClientReadToken, LocalAdminToken, LocalOwnerToken, NotifierWatchToken, SessionWriteToken,
};

/// 单条 `CursorStream` 慢连接待发缓冲区的默认字节硬上限（4 MiB）。
pub const DEFAULT_MAX_STREAM_BUFFER_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug)]
enum GrantInner {
    LocalOwner {
        read: ClientReadToken,
        write: SessionWriteToken,
        owner: LocalOwnerToken,
        admin: LocalAdminToken,
    },
    LocalAdmin {
        admin: LocalAdminToken,
    },
    RemoteClient {
        device_id: Box<str>,
        read: ClientReadToken,
        write: SessionWriteToken,
    },
    RemoteNotifier {
        device_id: Box<str>,
        notifier: NotifierWatchToken,
    },
}

/// 单个已建立连接在共享通信入口内持有的不可伪造权限凭证（闭合枚举隔离）。
///
/// 只能由 [`crate::trust::TrustGate`] 在准入核验成功后构造：
/// - `LocalOwner`：桌面工作台完整权限，持有会话读写令牌、本机 Owner 令牌与本机管理令牌；
/// - `LocalAdmin`：CLI 等本机管理与应急权限（见 ADR-0004），仅持有本机管理令牌
///   （结构上**物理不含 `ClientReadToken`、`SessionWriteToken` 与 `LocalOwnerToken`**，无法读写会话或执行会话审批）；
/// - `RemoteClient`：持有绑定设备标识的会话读写令牌（`owner_token()` 与 `admin_token()` 恒为 `None`）；
/// - `RemoteNotifier`：仅持有中继作用域提醒监听令牌（结构上**物理不含 `ClientReadToken`、`SessionWriteToken`、`LocalOwnerToken` 与 `LocalAdminToken`**）。
#[derive(Debug)]
pub struct ConnectionGrant {
    inner: GrantInner,
}

impl ConnectionGrant {
    pub(crate) const fn local_owner(
        read: ClientReadToken,
        write: SessionWriteToken,
        owner: LocalOwnerToken,
        admin: LocalAdminToken,
    ) -> Self {
        Self {
            inner: GrantInner::LocalOwner {
                read,
                write,
                owner,
                admin,
            },
        }
    }

    pub(crate) const fn local_admin(admin: LocalAdminToken) -> Self {
        Self {
            inner: GrantInner::LocalAdmin { admin },
        }
    }

    pub(crate) const fn remote_client(
        device_id: Box<str>,
        read: ClientReadToken,
        write: SessionWriteToken,
    ) -> Self {
        Self {
            inner: GrantInner::RemoteClient {
                device_id,
                read,
                write,
            },
        }
    }

    pub(crate) const fn remote_notifier(device_id: Box<str>, notifier: NotifierWatchToken) -> Self {
        Self {
            inner: GrantInner::RemoteNotifier {
                device_id,
                notifier,
            },
        }
    }

    /// 返回该连接在握手时被授予的权限范围。
    #[must_use]
    pub const fn access_scope(&self) -> AccessScope {
        match &self.inner {
            GrantInner::LocalOwner { .. } => AccessScope::LocalOwner,
            GrantInner::LocalAdmin { .. } => AccessScope::LocalAdmin,
            GrantInner::RemoteClient { .. } => AccessScope::RemoteClient,
            GrantInner::RemoteNotifier { .. } => AccessScope::RemoteNotifier,
        }
    }

    /// 返回远程连接的对端角色（本机连接恒为 `None`）。
    #[must_use]
    pub const fn remote_role(&self) -> Option<RemotePeerRole> {
        match &self.inner {
            GrantInner::LocalOwner { .. } | GrantInner::LocalAdmin { .. } => None,
            GrantInner::RemoteClient { .. } => Some(RemotePeerRole::Client),
            GrantInner::RemoteNotifier { .. } => Some(RemotePeerRole::Notifier),
        }
    }

    /// 返回远程连接绑定的已配对设备标识（本机连接恒为 `None`）。
    #[must_use]
    pub fn device_id(&self) -> Option<&str> {
        match &self.inner {
            GrantInner::LocalOwner { .. } | GrantInner::LocalAdmin { .. } => None,
            GrantInner::RemoteClient { device_id, .. }
            | GrantInner::RemoteNotifier { device_id, .. } => Some(device_id),
        }
    }

    /// 返回授权签发时绑定的认证代际（供 [`crate::trust::TrustGate::is_grant_current`] 复核撤销）。
    #[must_use]
    pub const fn auth_generation(&self) -> u64 {
        match &self.inner {
            GrantInner::LocalOwner { read, .. } | GrantInner::RemoteClient { read, .. } => {
                read.auth_generation()
            }
            GrantInner::LocalAdmin { .. } => 0,
            GrantInner::RemoteNotifier { notifier, .. } => notifier.auth_generation(),
        }
    }

    /// 借用连接持有的已核验会话只读凭证（`LocalAdmin` 与 `RemoteNotifier` 恒返回 `None`）。
    #[must_use]
    pub const fn read_token(&self) -> Option<&ClientReadToken> {
        match &self.inner {
            GrantInner::LocalOwner { read, .. } | GrantInner::RemoteClient { read, .. } => {
                Some(read)
            }
            GrantInner::LocalAdmin { .. } | GrantInner::RemoteNotifier { .. } => None,
        }
    }

    /// 借用连接持有的已核验会话写与审批凭证（`LocalAdmin` 与 `RemoteNotifier` 恒返回 `None`）。
    #[must_use]
    pub const fn write_token(&self) -> Option<&SessionWriteToken> {
        match &self.inner {
            GrantInner::LocalOwner { write, .. } | GrantInner::RemoteClient { write, .. } => {
                Some(write)
            }
            GrantInner::LocalAdmin { .. } | GrantInner::RemoteNotifier { .. } => None,
        }
    }

    /// 借用桌面工作台完整本机 Owner 凭证（`LocalAdmin`、`RemoteClient` 与 `RemoteNotifier` 恒返回 `None`）。
    #[must_use]
    pub const fn owner_token(&self) -> Option<&LocalOwnerToken> {
        match &self.inner {
            GrantInner::LocalOwner { owner, .. } => Some(owner),
            GrantInner::LocalAdmin { .. }
            | GrantInner::RemoteClient { .. }
            | GrantInner::RemoteNotifier { .. } => None,
        }
    }

    /// 借用本机管理与应急凭证（`LocalOwner` 与 `LocalAdmin` 返回 `Some`，远程连接恒返回 `None`）。
    #[must_use]
    pub const fn admin_token(&self) -> Option<&LocalAdminToken> {
        match &self.inner {
            GrantInner::LocalOwner { admin, .. } | GrantInner::LocalAdmin { admin } => Some(admin),
            GrantInner::RemoteClient { .. } | GrantInner::RemoteNotifier { .. } => None,
        }
    }

    /// 借用外部推送中继摘要监听凭证（仅 `RemoteNotifier` 返回 `Some`）。
    #[must_use]
    pub const fn notifier_token(&self) -> Option<&NotifierWatchToken> {
        match &self.inner {
            GrantInner::RemoteNotifier { notifier, .. } => Some(notifier),
            GrantInner::LocalOwner { .. }
            | GrantInner::LocalAdmin { .. }
            | GrantInner::RemoteClient { .. } => None,
        }
    }
}
/// 待发缓冲队列中已完成按锚点合并的单条有序流增量帧。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BufferedStreamDelta {
    /// 最新合并后的事件定序戳（保留首次 `anchor_seq`，携带最新 `event_seq`）。
    pub stamp: TimelineEventStamp,
    /// 该条目采用的合并模式。
    pub merge_mode: DeltaMergeMode,
    /// 该帧是否由多条增量折叠合并而成。
    pub coalesced: bool,
    /// 合并后的载荷文本或序列化状态。
    pub payload: String,
}

/// 向连接待发缓冲推入一条实时增量后的处理结果。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CoalesceOutcome {
    /// 增量已入队（直接排入或跨交错帧合并至既有同 `anchor_seq` 槽位）。
    Buffered,
    /// 时间线已换代：旧代际的待发帧已全部丢弃，新增量已作为新代际首个待发帧入队。
    ///
    /// 调用方必须先向客户端下发换代重置通知，再排空新代际帧。
    GenerationReset {
        /// 被替换的旧时间线代际。
        previous_generation: TimelineGeneration,
        /// 被丢弃的旧代际待发槽位数。
        dropped_frames: usize,
    },
    /// 慢连接待发字节数超出硬上限，已清空积压缓冲并生成 `StreamLagged` 降级通知。
    Lagged(StreamLaggedNotice),
}

/// 单连接 `CursorStream` 跨主子交错帧按 `anchor_seq` 索引合并与慢流有界保护器。
///
/// 当主会话并行运行多个子 Agent 时，事件流呈 `[SubA#10, SubB#11, SubA#10, SubB#11]` 交错排列；
/// 本缓冲器对仍在未发出窗口内的同 `anchor_seq` 条目执行跨帧原位合并（`Append` 拼接文本、`Replace` 覆盖状态），
/// 并将更新后的槽位移至待发队尾，确保吐出序列的 `event_seq` 严格单调递增且不超内存硬上限。
#[derive(Debug)]
pub struct IndexedStreamCoalescer {
    max_buffer_bytes: usize,
    active_generation: Option<TimelineGeneration>,
    next_slot_id: u64,
    order: VecDeque<u64>,
    slots_by_id: HashMap<u64, BufferedStreamDelta>,
    slot_id_by_anchor: HashMap<NonZeroU64, u64>,
    buffered_bytes: usize,
}

impl IndexedStreamCoalescer {
    /// 以指定单连接最大缓冲字节上限创建索引合并器（上限至少为 1 字节）。
    #[must_use]
    pub fn with_max_bytes(max_buffer_bytes: usize) -> Self {
        Self {
            max_buffer_bytes: max_buffer_bytes.max(1),
            active_generation: None,
            next_slot_id: 0,
            order: VecDeque::new(),
            slots_by_id: HashMap::new(),
            slot_id_by_anchor: HashMap::new(),
            buffered_bytes: 0,
        }
    }

    /// 返回当前待发缓冲区的累计载荷字节数。
    #[must_use]
    pub const fn buffered_bytes(&self) -> usize {
        self.buffered_bytes
    }

    /// 返回当前待发缓冲区的独立锚点槽位数。
    #[must_use]
    pub fn pending_len(&self) -> usize {
        self.slots_by_id.len()
    }

    fn clear_all(&mut self) {
        self.order.clear();
        self.slots_by_id.clear();
        self.slot_id_by_anchor.clear();
        self.buffered_bytes = 0;
    }

    /// 推入一条新定序的流增量帧并执行跨交错帧索引合并及字节硬上限核验。
    ///
    /// 合并语义：
    /// - `Append` 后接 `Append`：拼接文本，合并帧仍为 `Append`；
    /// - 后到 `Replace`：以新状态整体覆盖，合并帧为 `Replace`；
    /// - 先 `Replace` 后 `Append`：合并结果已是完整状态，合并帧**保持 `Replace`**，
    ///   防止客户端把整段状态再追加到旧内容之后。
    ///
    /// 慢连接判定：仅当推入前已有积压且推入后总字节超出上限时清空并返回 `Lagged`；
    /// 空闲连接上的单个超限帧照常入队（超大载荷应由上游改走 `Blob` 旁路）。
    pub fn push(
        &mut self,
        stamp: TimelineEventStamp,
        merge_mode: DeltaMergeMode,
        payload: String,
    ) -> CoalesceOutcome {
        let mut reset = None;
        if self.active_generation != Some(stamp.generation()) {
            if let Some(previous_generation) = self.active_generation {
                reset = Some((previous_generation, self.slots_by_id.len()));
            }
            self.clear_all();
            self.active_generation = Some(stamp.generation());
        }
        let had_backlog = !self.slots_by_id.is_empty();

        let anchor = stamp.anchor_seq();
        if let Some(&slot_id) = self.slot_id_by_anchor.get(&anchor)
            && let Some(mut existing) = self.slots_by_id.remove(&slot_id)
        {
            self.buffered_bytes = self.buffered_bytes.saturating_sub(existing.payload.len());
            match merge_mode {
                DeltaMergeMode::Append => existing.payload.push_str(&payload),
                DeltaMergeMode::Replace => {
                    existing.payload = payload;
                    existing.merge_mode = DeltaMergeMode::Replace;
                }
            }
            existing.stamp = stamp;
            existing.coalesced = true;
            self.buffered_bytes = self.buffered_bytes.saturating_add(existing.payload.len());

            let new_id = self.alloc_slot_id();
            self.slot_id_by_anchor.insert(anchor, new_id);
            self.slots_by_id.insert(new_id, existing);
            self.order.push_back(new_id);
        } else {
            let new_id = self.alloc_slot_id();
            self.buffered_bytes = self.buffered_bytes.saturating_add(payload.len());
            self.slot_id_by_anchor.insert(anchor, new_id);
            self.slots_by_id.insert(
                new_id,
                BufferedStreamDelta {
                    stamp,
                    merge_mode,
                    coalesced: false,
                    payload,
                },
            );
            self.order.push_back(new_id);
        }

        if had_backlog && self.buffered_bytes > self.max_buffer_bytes {
            self.clear_all();
            return CoalesceOutcome::Lagged(StreamLaggedNotice {
                generation: stamp.generation(),
                watermark_event_seq: stamp.event_seq().get(),
            });
        }

        match reset {
            Some((previous_generation, dropped_frames)) => CoalesceOutcome::GenerationReset {
                previous_generation,
                dropped_frames,
            },
            None => CoalesceOutcome::Buffered,
        }
    }

    /// 按严格递增的 `event_seq` 顺序排空并返回当前全部待发送帧。
    pub fn drain(&mut self) -> Vec<BufferedStreamDelta> {
        let mut out = Vec::with_capacity(self.slots_by_id.len());
        while let Some(slot_id) = self.order.pop_front() {
            if let Some(delta) = self.slots_by_id.remove(&slot_id) {
                out.push(delta);
            }
        }
        self.slot_id_by_anchor.clear();
        self.buffered_bytes = 0;
        out
    }

    const fn alloc_slot_id(&mut self) -> u64 {
        let id = self.next_slot_id;
        self.next_slot_id = self.next_slot_id.wrapping_add(1);
        id
    }
}

impl Default for IndexedStreamCoalescer {
    fn default() -> Self {
        Self::with_max_bytes(DEFAULT_MAX_STREAM_BUFFER_BYTES)
    }
}
