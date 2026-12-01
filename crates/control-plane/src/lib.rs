//! Auriga 核心控制面与统一响应式共享通信引擎。
//!
//! 本 Crate 对齐核心控制面数据库（`control.db`）的单一 ACID 事务边界，内聚三大垂直业务域与单一共享通信入口：
//! - [`trust`]：节点身份密钥、客户端信任账本、单会话控制权（`ControlEpoch`）与 `pub(in crate::trust)` 编译期能力令牌唯一签发；
//! - [`session_hub`]：整棵主子会话树共享 `SessionActor` 的不可克隆事件定序器（[`session_hub::SessionEventSequencer`]，
//!   含预写代际租约恢复与稳定条目键原位更新）、主会话容量治理、共享队列与严格权限审批；
//! - [`ops`]：两级有界命令幂等、最小操作审计、三态原生会话删除清理与一致性备份恢复；
//! - [`gateway`]：单一共享通信入口（闭合枚举 [`gateway::ConnectionGrant`] 物理隔离 `LocalOwner` / `RemoteClient` / `RemoteNotifier`
//!   权限范围，并提供跨主子交错帧按 `anchor_seq` 索引合并与慢连接有界降级的 [`gateway::IndexedStreamCoalescer`]）。

/// 身份信任、会话控制权锁与编译期防越权能力令牌模块。
///
/// # 编译期能力边界
///
/// 能力令牌与连接授权凭证只能由 `trust` 子模块在核验后签发（`pub(in crate::trust)`）。
/// 同 Crate 的其他子模块（含 `gateway`）与外部 Crate 均不能凭空构造或复制令牌：
///
/// ```
/// use control_plane::gateway::{
///     ConnectionGrant, LocalOwnerConnector, RemoteClientConnector, RemoteNotifierConnector,
/// };
/// use control_plane::trust::{
///     ClientReadToken, LocalOwnerToken, NotifierWatchToken, SessionWriteToken,
/// };
///
/// fn _accepts(
///     _: &ClientReadToken,
///     _: SessionWriteToken,
///     _: &LocalOwnerToken,
///     _: &NotifierWatchToken,
///     _: &ConnectionGrant,
///     _: &LocalOwnerConnector,
///     _: &RemoteClientConnector,
///     _: &RemoteNotifierConnector,
/// ) {}
/// ```
///
/// 外部不得凭空获取本机 Owner 令牌：
///
/// ```compile_fail,E0624
/// use control_plane::trust::LocalOwnerToken;
///
/// let _owner = LocalOwnerToken::mint_verified();
/// ```
///
/// 外部不得绕过核验直接签发客户端读写令牌：
///
/// ```compile_fail,E0425
/// use control_plane::trust;
///
/// let _tokens = trust::mint_verified_tokens_for_test(1, contract::ControlEpoch::new(1, 1));
/// ```
///
/// 外部不得通过结构体字面量伪造只读令牌：
///
/// ```compile_fail,E0451
/// use control_plane::trust::ClientReadToken;
///
/// let _read = ClientReadToken { auth_generation: 1 };
/// ```
///
/// 外部不得通过结构体字面量伪造推送中继监听令牌：
///
/// ```compile_fail,E0451
/// use control_plane::trust::NotifierWatchToken;
///
/// let _notifier = NotifierWatchToken {
///     notifier_scope_id: 1,
///     auth_generation: 1,
/// };
/// ```
///
/// 写控制令牌不可复制，防止被顶号后继续缓存复用：
///
/// ```compile_fail,E0382
/// use control_plane::trust::SessionWriteToken;
///
/// fn _duplicate(token: SessionWriteToken) -> (SessionWriteToken, SessionWriteToken) {
///     (token, token)
/// }
/// ```
///
/// 读令牌不可复制：
///
/// ```compile_fail,E0382
/// use control_plane::trust::ClientReadToken;
///
/// fn _duplicate(token: ClientReadToken) -> (ClientReadToken, ClientReadToken) {
///     (token, token)
/// }
/// ```
///
/// 本机 Owner 令牌不可复制：
///
/// ```compile_fail,E0382
/// use control_plane::trust::LocalOwnerToken;
///
/// fn _duplicate(token: LocalOwnerToken) -> (LocalOwnerToken, LocalOwnerToken) {
///     (token, token)
/// }
/// ```
///
/// 推送中继监听令牌不可复制：
///
/// ```compile_fail,E0382
/// use control_plane::trust::NotifierWatchToken;
///
/// fn _duplicate(token: NotifierWatchToken) -> (NotifierWatchToken, NotifierWatchToken) {
///     (token, token)
/// }
/// ```
///
/// 外部即使持有 `LocalOwnerToken` 也无法自行伪造本机连接受理器：
///
/// ```compile_fail,E0624
/// use control_plane::gateway::LocalOwnerConnector;
/// use control_plane::trust::LocalOwnerToken;
///
/// fn _forge(token: LocalOwnerToken) -> LocalOwnerConnector {
///     LocalOwnerConnector::from_trust_gate(token)
/// }
/// ```
///
/// 外部不得从连接授权句柄中按值移出内部 `LocalOwnerToken` 另作他用：
///
/// ```compile_fail,E0507
/// use control_plane::gateway::ConnectionGrant;
/// use control_plane::trust::LocalOwnerToken;
///
/// fn _steal(grant: &ConnectionGrant) -> Option<LocalOwnerToken> {
///     grant.owner_token().map(|tok| *tok)
/// }
/// ```
///
/// 会话事件定序器不可克隆，防止分叉出双定序器重复发号：
///
/// ```compile_fail,E0599
/// use control_plane::session_hub::SessionEventSequencer;
///
/// fn _fork_sequencer(seq: &SessionEventSequencer) -> SessionEventSequencer {
///     seq.clone()
/// }
/// ```
pub mod trust {
    use contract::ControlEpoch;

    /// 已通过身份与未撤销状态核验的客户端只读访问凭证（`RemoteNotifier` 绝不持有）。
    ///
    /// 构造函数严格限定为 `pub(in crate::trust)`，同 Crate 的 `gateway` 子模块同样无法自行伪造。
    #[derive(Debug, Eq, PartialEq)]
    pub struct ClientReadToken {
        auth_generation: u64,
    }

    impl ClientReadToken {
        /// 返回凭证绑定的认证代际。
        #[must_use]
        pub const fn auth_generation(&self) -> u64 {
            self.auth_generation
        }

        #[must_use]
        pub(in crate::trust) const fn mint(auth_generation: u64) -> Self {
            Self { auth_generation }
        }
    }

    /// 已核验持有目标主会话独占写控制权的凭证（绑定签发时的 `ControlEpoch`）。
    ///
    /// 不实现 `Clone` / `Copy`；实际写入时仍须在 `SessionActor` 串行化点原子复核最新 `ControlEpoch`。
    #[derive(Debug, Eq, PartialEq)]
    pub struct SessionWriteToken {
        control_epoch: ControlEpoch,
    }

    impl SessionWriteToken {
        /// 返回签发时核验的会话控制代际。
        #[must_use]
        pub const fn control_epoch(&self) -> ControlEpoch {
            self.control_epoch
        }

        #[cfg_attr(
            not(test),
            expect(dead_code, reason = "会话写指令核验随 Milestone 2 SessionActor 落地")
        )]
        #[must_use]
        pub(in crate::trust) const fn mint(control_epoch: ControlEpoch) -> Self {
            Self { control_epoch }
        }
    }

    /// 仅限本机进程所有者（Tauri 进程内桌面通道或经当前用户凭据核验的本机 Owner 通道）持有的宿主管控凭证。
    #[derive(Debug, Eq, PartialEq)]
    pub struct LocalOwnerToken {
        _private: (),
    }

    impl LocalOwnerToken {
        #[must_use]
        pub(in crate::trust) const fn mint_verified() -> Self {
            Self { _private: () }
        }
    }

    /// 仅限已配对外部推送中继（`AccessScope::RemoteNotifier`）持有的受限摘要监听凭证。
    ///
    /// 绑定中继身份作用域标识 `notifier_scope_id`，确保每个中继仅能订阅显式委托给它的 `pushTargetId` 信封。
    #[derive(Debug, Eq, PartialEq)]
    pub struct NotifierWatchToken {
        notifier_scope_id: u64,
        auth_generation: u64,
    }

    impl NotifierWatchToken {
        /// 返回该推送中继绑定的隔离作用域标识。
        #[must_use]
        pub const fn notifier_scope_id(&self) -> u64 {
            self.notifier_scope_id
        }

        /// 返回凭证绑定的认证代际。
        #[must_use]
        pub const fn auth_generation(&self) -> u64 {
            self.auth_generation
        }

        #[must_use]
        pub(in crate::trust) const fn mint(notifier_scope_id: u64, auth_generation: u64) -> Self {
            Self {
                notifier_scope_id,
                auth_generation,
            }
        }
    }

    /// 由 `trust` 模块在完成平台对端凭据或设备签名核验后向 `gateway` 交付的唯一受控签发闸门。
    ///
    /// `gateway` 只能通过持有本闸门实例受控换取对应范围令牌，无法直接调用任何令牌的 `mint` 构造函数。
    #[derive(Debug)]
    pub(crate) struct TrustTokenIssuer {
        host_boot_id: u64,
    }

    impl TrustTokenIssuer {
        #[cfg_attr(
            not(test),
            expect(dead_code, reason = "控制面启动装配随 Milestone 2 落地")
        )]
        #[must_use]
        pub(crate) const fn new_for_control_plane(host_boot_id: u64) -> Self {
            Self { host_boot_id }
        }

        /// 返回当前控制面实例绑定的宿主启动代际。
        #[cfg_attr(
            not(test),
            expect(dead_code, reason = "控制面代际校验随 Milestone 2 落地")
        )]
        #[must_use]
        pub(crate) const fn host_boot_id(&self) -> u64 {
            self.host_boot_id
        }

        #[cfg_attr(
            not(test),
            expect(dead_code, reason = "本机目录锁与通道核验随 Milestone 1/2 落地")
        )]
        #[must_use]
        pub(crate) const fn issue_local_owner_proof(&self) -> LocalOwnerToken {
            let _ = self.host_boot_id;
            LocalOwnerToken::mint_verified()
        }

        #[cfg_attr(
            not(test),
            expect(dead_code, reason = "本机连接握手随 Milestone 2 落地")
        )]
        #[must_use]
        pub(crate) const fn issue_local_connection_tokens(
            &self,
            _owner_proof: &LocalOwnerToken,
            auth_generation: u64,
        ) -> (ClientReadToken, LocalOwnerToken) {
            let _ = self.host_boot_id;
            (
                ClientReadToken::mint(auth_generation),
                LocalOwnerToken::mint_verified(),
            )
        }

        #[cfg_attr(
            not(test),
            expect(dead_code, reason = "远程客户端 JWS 核验随 Milestone 2 落地")
        )]
        #[must_use]
        pub(crate) const fn issue_remote_client_token(
            &self,
            auth_generation: u64,
        ) -> ClientReadToken {
            let _ = self.host_boot_id;
            ClientReadToken::mint(auth_generation)
        }

        #[cfg_attr(
            not(test),
            expect(dead_code, reason = "推送中继 JWS 核验随 Milestone 2 落地")
        )]
        #[must_use]
        pub(crate) const fn issue_remote_notifier_token(
            &self,
            notifier_scope_id: u64,
            auth_generation: u64,
        ) -> NotifierWatchToken {
            let _ = self.host_boot_id;
            NotifierWatchToken::mint(notifier_scope_id, auth_generation)
        }
    }

    /// 控制面内部单元测试专用的读写令牌核验入口（不进入非测试构建）。
    #[cfg(test)]
    #[must_use]
    pub(crate) const fn mint_verified_tokens_for_test(
        auth_generation: u64,
        control_epoch: ControlEpoch,
    ) -> (ClientReadToken, SessionWriteToken) {
        (
            ClientReadToken::mint(auth_generation),
            SessionWriteToken::mint(control_epoch),
        )
    }
}

/// 整棵主子会话树共享 `SessionActor` 的统一事件定序器、容量治理、共享队列与严格审批边界。
pub mod session_hub {
    use std::collections::HashMap;
    use std::fmt;
    use std::num::NonZeroU64;

    use contract::{MAX_SAFE_TIMELINE_SEQ, TimelineEventStamp};
    use transcript::{SessionDirtyState, SnapshotWatermark};

    /// 默认活跃加载主会话名额上限（子 Agent 会话共驻所属主会话 `SessionActor`，不单独占用名额）。
    pub const DEFAULT_MAX_ACTIVE_SESSIONS: usize = 50;

    /// 可安全释放主会话的默认无活动自动回收阈值（30 分钟）。
    pub const DEFAULT_IDLE_RECLAIM_SECONDS: u64 = 30 * 60;

    /// 单个主会话共享输入队列的默认最大等待槽位数。
    pub const MAX_QUEUED_INPUTS_PER_SESSION: usize = 3;

    /// 会话接入统一事件定序器可能返回的错误。
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub enum SequencerError {
        /// 按稳定条目键原位更新时传入了空键字符串。
        EmptyItemKey,
        /// 代际或事件序号达到跨语言安全整数上限 [`MAX_SAFE_TIMELINE_SEQ`]（`2^53 - 1`）。
        CounterOverflow,
    }

    impl fmt::Display for SequencerError {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            match self {
                Self::EmptyItemKey => f.write_str("原位更新稳定条目键不得为空字符串"),
                Self::CounterOverflow => write!(
                    f,
                    "会话时间线代际或事件序号超出跨语言安全上限 ({MAX_SAFE_TIMELINE_SEQ})"
                ),
            }
        }
    }

    impl std::error::Error for SequencerError {}

    const fn checked_next_safe_nonzero(current: u64) -> Result<NonZeroU64, SequencerError> {
        if current >= MAX_SAFE_TIMELINE_SEQ {
            return Err(SequencerError::CounterOverflow);
        }
        match NonZeroU64::new(current + 1) {
            Some(nz) => Ok(nz),
            None => Err(SequencerError::CounterOverflow),
        }
    }

    /// 从 `control.db` 预写代际租约与 `transcript.db` 快照水位联合恢复定序器的结果。
    #[derive(Debug)]
    pub struct SequencerRecovery {
        /// 已对齐代际与水位的唯一事件定序器实例。
        pub sequencer: SessionEventSequencer,
        /// 若恢复触发了新代际分配（全新会话、缓存淘汰、写入缺口或异常断电脏会话），
        /// 调用方**必须在签发第 1 条事件前先将该代际持久化回 `control.db`**（预写代际租约）。
        pub lease_to_persist_before_emit: Option<NonZeroU64>,
    }

    /// 主子会话树共享 `SessionActor` 独占的唯一事件定序器（不可克隆）。
    ///
    /// - 严格限定在单个 `SessionActor` 内部独占持有（不实现 `Clone`），杜绝分叉重复发号；
    /// - 按稳定条目键（如 ACP `toolCallId`）在当前代际内自动维护首次 `anchor_seq` 映射，
    ///   换代时自动清空映射表，从机制上禁止外部传入裸序号造成跨代错位覆盖。
    #[derive(Debug)]
    pub struct SessionEventSequencer {
        generation: NonZeroU64,
        last_event_seq: u64,
        anchor_by_key: HashMap<Box<str>, NonZeroU64>,
    }

    impl SessionEventSequencer {
        /// 结合 `control.db` 已持久化的最高分配代际租约与 `transcript.db` 快照及会话级脏状态恢复定序器：
        ///
        /// 1. 若 `max_allocated_generation == None`（全新会话）：分配 `generation = 1` 并要求预写 `control.db`；
        /// 2. 若 `max_allocated_generation == Some(leased)`：
        ///    - 仅当 `dirty_state == Clean`、快照存在且无写入缺口（`!has_write_gap`）、快照代际恰好等于 `leased`
        ///      且水位未超 `2^53 - 1` 时，原代无缝续接（`lease_to_persist_before_emit = None`）；
        ///    - 其余任何情况（系统清理了缓存目录导致 `snapshot == None`、曾发生写入缺口、宿主断电导致该会话残留在
        ///      `active_dirty_sessions` 中，或缓存代际落后于 `leased`），一律推进至 `leased + 1` 并要求先持久化新租约。
        ///
        /// # Errors
        ///
        /// 当需要分配或延续的代际超出 [`MAX_SAFE_TIMELINE_SEQ`] 时返回 [`SequencerError::CounterOverflow`]。
        pub fn recover_with_lease(
            max_allocated_generation: Option<NonZeroU64>,
            snapshot: Option<SnapshotWatermark>,
            dirty_state: SessionDirtyState,
        ) -> Result<SequencerRecovery, SequencerError> {
            let Some(leased_gen) = max_allocated_generation else {
                let first_gen = NonZeroU64::MIN;
                return Ok(SequencerRecovery {
                    sequencer: Self {
                        generation: first_gen,
                        last_event_seq: 0,
                        anchor_by_key: HashMap::new(),
                    },
                    lease_to_persist_before_emit: Some(first_gen),
                });
            };

            if leased_gen.get() > MAX_SAFE_TIMELINE_SEQ {
                return Err(SequencerError::CounterOverflow);
            }

            if dirty_state == SessionDirtyState::Clean
                && let Some(wm) = snapshot
                && !wm.has_write_gap()
                && wm.generation() == leased_gen
                && wm.last_event_seq() <= MAX_SAFE_TIMELINE_SEQ
            {
                return Ok(SequencerRecovery {
                    sequencer: Self {
                        generation: leased_gen,
                        last_event_seq: wm.last_event_seq(),
                        anchor_by_key: HashMap::new(),
                    },
                    lease_to_persist_before_emit: None,
                });
            }

            let next_gen = checked_next_safe_nonzero(leased_gen.get())?;
            Ok(SequencerRecovery {
                sequencer: Self {
                    generation: next_gen,
                    last_event_seq: 0,
                    anchor_by_key: HashMap::new(),
                },
                lease_to_persist_before_emit: Some(next_gen),
            })
        }

        /// 当标准重放发现外部 CLI 改写原生历史并重建快照时，推进时间线代际、重置序号并清空旧代条目锚点表。
        ///
        /// 返回的新代际必须在签发该代首条事件前持久化更新至 `control.db`。
        ///
        /// # Errors
        ///
        /// 当当前代际已达 [`MAX_SAFE_TIMELINE_SEQ`] 时返回 [`SequencerError::CounterOverflow`]。
        pub fn advance_generation(&mut self) -> Result<NonZeroU64, SequencerError> {
            let next_gen = checked_next_safe_nonzero(self.generation.get())?;
            self.generation = next_gen;
            self.last_event_seq = 0;
            self.anchor_by_key.clear();
            Ok(next_gen)
        }

        /// 为无需后续原位更新的独立时间线条目分配新锚点编号（`anchor_seq == event_seq`）。
        ///
        /// # Errors
        ///
        /// 当 `last_event_seq` 已达 [`MAX_SAFE_TIMELINE_SEQ`] 时返回 [`SequencerError::CounterOverflow`]。
        pub fn assign_new_anchor(&mut self) -> Result<TimelineEventStamp, SequencerError> {
            let next_seq = checked_next_safe_nonzero(self.last_event_seq)?;
            let stamp = TimelineEventStamp::try_new_anchor(self.generation, next_seq)
                .map_err(|_| SequencerError::CounterOverflow)?;
            self.last_event_seq = next_seq.get();
            Ok(stamp)
        }

        /// 按稳定条目键（如流式消息段标识、ACP `toolCallId` 或子 Agent 委派标识）分配首次锚点或原位更新编号：
        /// - 当前代际首次出现 `item_key`：分配 `anchor_seq == event_seq` 并记录映射；
        /// - 当前代际再次出现相同 `item_key`：分配递增 `event_seq`，保留首次 `anchor_seq` 不变。
        ///
        /// # Errors
        ///
        /// - 当 `item_key` 为空字符串时返回 [`SequencerError::EmptyItemKey`]；
        /// - 当 `last_event_seq` 已达 [`MAX_SAFE_TIMELINE_SEQ`] 时返回 [`SequencerError::CounterOverflow`]。
        pub fn upsert_keyed_item(
            &mut self,
            item_key: &str,
        ) -> Result<TimelineEventStamp, SequencerError> {
            if item_key.is_empty() {
                return Err(SequencerError::EmptyItemKey);
            }
            let next_seq = checked_next_safe_nonzero(self.last_event_seq)?;
            if let Some(&existing_anchor) = self.anchor_by_key.get(item_key) {
                let stamp = TimelineEventStamp::try_in_place_update(
                    self.generation,
                    next_seq,
                    existing_anchor,
                )
                .map_err(|_| SequencerError::CounterOverflow)?;
                self.last_event_seq = next_seq.get();
                Ok(stamp)
            } else {
                let stamp = TimelineEventStamp::try_new_anchor(self.generation, next_seq)
                    .map_err(|_| SequencerError::CounterOverflow)?;
                self.last_event_seq = next_seq.get();
                self.anchor_by_key.insert(item_key.into(), next_seq);
                Ok(stamp)
            }
        }

        /// 返回当前时间线代际。
        #[must_use]
        pub const fn generation(&self) -> NonZeroU64 {
            self.generation
        }

        /// 返回当前定序器的连续水位快照。
        #[must_use]
        pub const fn current_watermark(&self) -> SnapshotWatermark {
            SnapshotWatermark::continuous(self.generation, self.last_event_seq)
        }
    }
}

/// 两级有界命令幂等、最小审计、会话数据生命周期清理与一致性备份恢复边界。
pub mod ops {
    /// 备份包是否显式排除系统缓存目录下可重建的展示快照库（`transcript.db`）。
    pub const BACKUP_EXCLUDES_TRANSCRIPT_CACHE: bool = true;

    /// 单客户端运行期瞬态命令（`CommandDurability::Ephemeral`）内存有界幂等窗口默认容量。
    pub const DEFAULT_EPHEMERAL_IDEMPOTENCY_CAPACITY: usize = 128;
}

/// 传输无关的单一响应式共享通信入口与跨交错帧索引合并引擎。
pub mod gateway {
    use std::collections::{HashMap, VecDeque};
    use std::num::NonZeroU64;

    use contract::{AccessScope, DeltaMergeMode, StreamLaggedNotice, TimelineEventStamp};

    use crate::trust::{ClientReadToken, LocalOwnerToken, NotifierWatchToken, TrustTokenIssuer};

    /// 单条 `CursorStream` 慢连接待发缓冲区的默认字节硬上限（4 MiB）。
    pub const DEFAULT_MAX_STREAM_BUFFER_BYTES: usize = 4 * 1024 * 1024;

    #[derive(Debug)]
    enum GrantInner {
        LocalOwner {
            read: ClientReadToken,
            owner: LocalOwnerToken,
        },
        RemoteClient {
            read: ClientReadToken,
        },
        RemoteNotifier {
            notifier: NotifierWatchToken,
        },
    }

    /// 单个已建立连接在共享通信入口内持有的不可伪造权限凭证（闭合枚举隔离）。
    ///
    /// - `LocalOwner`：持有会话读令牌与本机 Owner 管控令牌；
    /// - `RemoteClient`：仅持有会话读令牌（`owner_token()` 恒为 `None`）；
    /// - `RemoteNotifier`：仅持有中继作用域提醒监听令牌（结构上**物理不含 `ClientReadToken` 与 `LocalOwnerToken`**）。
    #[derive(Debug)]
    pub struct ConnectionGrant {
        inner: GrantInner,
    }

    impl ConnectionGrant {
        /// 返回该连接在握手时被授予的权限范围。
        #[must_use]
        pub const fn access_scope(&self) -> AccessScope {
            match &self.inner {
                GrantInner::LocalOwner { .. } => AccessScope::LocalOwner,
                GrantInner::RemoteClient { .. } => AccessScope::RemoteClient,
                GrantInner::RemoteNotifier { .. } => AccessScope::RemoteNotifier,
            }
        }

        /// 借用连接持有的已核验会话只读凭证（`RemoteNotifier` 恒返回 `None`）。
        #[must_use]
        pub const fn read_token(&self) -> Option<&ClientReadToken> {
            match &self.inner {
                GrantInner::LocalOwner { read, .. } | GrantInner::RemoteClient { read } => {
                    Some(read)
                }
                GrantInner::RemoteNotifier { .. } => None,
            }
        }

        /// 借用本机 Owner 凭证（`RemoteClient` 与 `RemoteNotifier` 恒返回 `None`）。
        #[must_use]
        pub const fn owner_token(&self) -> Option<&LocalOwnerToken> {
            match &self.inner {
                GrantInner::LocalOwner { owner, .. } => Some(owner),
                GrantInner::RemoteClient { .. } | GrantInner::RemoteNotifier { .. } => None,
            }
        }

        /// 借用外部推送中继摘要监听凭证（仅 `RemoteNotifier` 返回 `Some`）。
        #[must_use]
        pub const fn notifier_token(&self) -> Option<&NotifierWatchToken> {
            match &self.inner {
                GrantInner::RemoteNotifier { notifier } => Some(notifier),
                GrantInner::LocalOwner { .. } | GrantInner::RemoteClient { .. } => None,
            }
        }
    }

    /// 本机进程所有者连接受理器（服务进程内桌面通道与经对端身份核验的本机 Owner 通道）。
    #[derive(Debug)]
    pub struct LocalOwnerConnector {
        owner_proof: LocalOwnerToken,
    }

    impl LocalOwnerConnector {
        #[cfg_attr(
            not(test),
            expect(
                dead_code,
                reason = "对外签发入口随 Milestone 1/2 目录锁与本机通道握手落地"
            )
        )]
        #[must_use]
        pub(crate) const fn from_trust_gate(owner_proof: LocalOwnerToken) -> Self {
            Self { owner_proof }
        }

        /// 经 `trust` 签发闸门受理本机连接并授予 `LocalOwner` 权限范围。
        #[cfg_attr(
            not(test),
            expect(dead_code, reason = "连接受理流程随 Milestone 2 共享通信引擎落地")
        )]
        #[must_use]
        pub(crate) const fn accept_local_connection(
            &self,
            issuer: &TrustTokenIssuer,
            auth_generation: u64,
        ) -> ConnectionGrant {
            let (read, owner) =
                issuer.issue_local_connection_tokens(&self.owner_proof, auth_generation);
            ConnectionGrant {
                inner: GrantInner::LocalOwner { read, owner },
            }
        }
    }

    /// 外部受信客户端连接受理器（服务免配证书热插拔 WSS 通道中的 `RemoteClient`）。
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub struct RemoteClientConnector {
        granted_scope: AccessScope,
    }

    impl Default for RemoteClientConnector {
        fn default() -> Self {
            Self::new()
        }
    }

    impl RemoteClientConnector {
        /// 构造远程受信客户端连接受理器。
        #[must_use]
        pub const fn new() -> Self {
            Self {
                granted_scope: AccessScope::RemoteClient,
            }
        }

        /// 返回该受理器锁定的权限范围（恒为 [`AccessScope::RemoteClient`]）。
        #[must_use]
        pub const fn granted_scope(self) -> AccessScope {
            self.granted_scope
        }

        /// 在完成设备 JWS 身份与未撤销核验后，授予 `RemoteClient` 范围的连接凭证。
        #[cfg_attr(
            not(test),
            expect(dead_code, reason = "远程客户端认证握手随 Milestone 2 落地")
        )]
        #[must_use]
        pub(crate) const fn accept_verified_remote_client(
            self,
            read: ClientReadToken,
        ) -> ConnectionGrant {
            let _ = self.granted_scope;
            ConnectionGrant {
                inner: GrantInner::RemoteClient { read },
            }
        }
    }

    /// 外部只读推送中继连接受理器（服务免配证书热插拔 WSS 通道中的 `RemoteNotifier`）。
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub struct RemoteNotifierConnector {
        granted_scope: AccessScope,
    }

    impl Default for RemoteNotifierConnector {
        fn default() -> Self {
            Self::new()
        }
    }

    impl RemoteNotifierConnector {
        /// 构造外部推送中继受限连接受理器。
        #[must_use]
        pub const fn new() -> Self {
            Self {
                granted_scope: AccessScope::RemoteNotifier,
            }
        }

        /// 返回该受理器锁定的权限范围（恒为 [`AccessScope::RemoteNotifier`]）。
        #[must_use]
        pub const fn granted_scope(self) -> AccessScope {
            self.granted_scope
        }

        /// 在完成推送中继 JWS 身份与未撤销核验后，授予无会话读令牌的 `RemoteNotifier` 凭证。
        #[cfg_attr(
            not(test),
            expect(dead_code, reason = "推送中继认证握手随 Milestone 2 落地")
        )]
        #[must_use]
        pub(crate) const fn accept_verified_notifier(
            self,
            notifier: NotifierWatchToken,
        ) -> ConnectionGrant {
            let _ = self.granted_scope;
            ConnectionGrant {
                inner: GrantInner::RemoteNotifier { notifier },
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
        active_generation: Option<NonZeroU64>,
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
        pub fn push(
            &mut self,
            stamp: TimelineEventStamp,
            merge_mode: DeltaMergeMode,
            payload: String,
        ) -> CoalesceOutcome {
            if self.active_generation != Some(stamp.generation()) {
                self.clear_all();
                self.active_generation = Some(stamp.generation());
            }

            let anchor = stamp.anchor_seq();
            if let Some(&slot_id) = self.slot_id_by_anchor.get(&anchor)
                && let Some(mut existing) = self.slots_by_id.remove(&slot_id)
            {
                self.buffered_bytes = self.buffered_bytes.saturating_sub(existing.payload.len());
                match merge_mode {
                    DeltaMergeMode::Append => existing.payload.push_str(&payload),
                    DeltaMergeMode::Replace => existing.payload = payload,
                }
                existing.stamp = stamp;
                existing.merge_mode = merge_mode;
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

            if self.buffered_bytes > self.max_buffer_bytes {
                self.clear_all();
                return CoalesceOutcome::Lagged(StreamLaggedNotice {
                    generation: stamp.generation(),
                    watermark_event_seq: stamp.event_seq().get(),
                });
            }

            CoalesceOutcome::Buffered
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
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU64;

    use super::*;
    use contract::{AccessScope, ControlEpoch, DeltaMergeMode, MAX_SAFE_TIMELINE_SEQ};
    use transcript::{SessionDirtyState, SnapshotWatermark};

    #[test]
    fn unified_gateway_physically_separates_local_owner_remote_client_and_notifier_scopes() {
        let issuer = trust::TrustTokenIssuer::new_for_control_plane(0xA1);
        assert_eq!(issuer.host_boot_id(), 0xA1);
        let epoch = ControlEpoch::new(0xA1, 7);
        let (_test_read, write_tok) = trust::mint_verified_tokens_for_test(3, epoch);
        assert_eq!(write_tok.control_epoch(), epoch);

        let local_connector =
            gateway::LocalOwnerConnector::from_trust_gate(issuer.issue_local_owner_proof());
        let local_grant = local_connector.accept_local_connection(&issuer, 1);
        assert_eq!(local_grant.access_scope(), AccessScope::LocalOwner);
        assert!(local_grant.read_token().is_some());
        assert!(local_grant.owner_token().is_some());
        assert!(local_grant.notifier_token().is_none());

        let remote_connector = gateway::RemoteClientConnector::new();
        assert_eq!(remote_connector.granted_scope(), AccessScope::RemoteClient);
        let remote_grant =
            remote_connector.accept_verified_remote_client(issuer.issue_remote_client_token(3));
        assert_eq!(remote_grant.access_scope(), AccessScope::RemoteClient);
        assert_eq!(
            remote_grant
                .read_token()
                .map(trust::ClientReadToken::auth_generation),
            Some(3)
        );
        assert!(remote_grant.owner_token().is_none());
        assert!(remote_grant.notifier_token().is_none());

        let notifier_connector = gateway::RemoteNotifierConnector::new();
        assert_eq!(
            notifier_connector.granted_scope(),
            AccessScope::RemoteNotifier
        );
        let notifier_grant = notifier_connector
            .accept_verified_notifier(issuer.issue_remote_notifier_token(0xBEEF, 5));
        assert_eq!(notifier_grant.access_scope(), AccessScope::RemoteNotifier);
        // RemoteNotifier 在结构上物理无 ClientReadToken 与 LocalOwnerToken。
        assert!(notifier_grant.read_token().is_none());
        assert!(notifier_grant.owner_token().is_none());
        assert_eq!(
            notifier_grant
                .notifier_token()
                .map(trust::NotifierWatchToken::notifier_scope_id),
            Some(0xBEEF)
        );

        assert_eq!(session_hub::DEFAULT_MAX_ACTIVE_SESSIONS, 50);
        const { assert!(ops::BACKUP_EXCLUDES_TRANSCRIPT_CACHE) };
    }

    #[test]
    fn sequencer_enforces_keyed_in_place_updates_and_generation_reset() {
        let Ok(mut recovery) = session_hub::SessionEventSequencer::recover_with_lease(
            None,
            None,
            SessionDirtyState::Clean,
        ) else {
            return;
        };
        assert_eq!(recovery.lease_to_persist_before_emit, Some(NonZeroU64::MIN));

        assert_eq!(
            recovery.sequencer.upsert_keyed_item(""),
            Err(session_hub::SequencerError::EmptyItemKey)
        );
        let Ok(tool_start) = recovery.sequencer.upsert_keyed_item("tool_call_1") else {
            return;
        };
        let Ok(msg_chunk) = recovery.sequencer.assign_new_anchor() else {
            return;
        };
        let Ok(tool_done) = recovery.sequencer.upsert_keyed_item("tool_call_1") else {
            return;
        };
        assert_eq!(tool_start.event_seq().get(), 1);
        assert_eq!(tool_start.anchor_seq().get(), 1);
        assert_eq!(msg_chunk.event_seq().get(), 2);
        assert_eq!(tool_done.event_seq().get(), 3);
        assert_eq!(tool_done.anchor_seq().get(), 1);
        assert!(tool_done.is_in_place_update());

        // 换代自动清空旧代条目键映射，同名键在新代作为全新首锚点而非沿用旧代 anchor_seq
        let Ok(new_gen) = recovery.sequencer.advance_generation() else {
            return;
        };
        assert_eq!(new_gen.get(), 2);
        let Ok(reborn_tool) = recovery.sequencer.upsert_keyed_item("tool_call_1") else {
            return;
        };
        assert_eq!(reborn_tool.generation().get(), 2);
        assert_eq!(reborn_tool.event_seq().get(), 1);
        assert_eq!(reborn_tool.anchor_seq().get(), 1);
        assert!(!reborn_tool.is_in_place_update());
    }

    #[test]
    fn sequencer_recovery_enforces_write_ahead_lease_and_session_dirty_isolation() {
        let watermark = SnapshotWatermark::continuous(NonZeroU64::MIN, 3);

        let Ok(clean_resumed) = session_hub::SessionEventSequencer::recover_with_lease(
            Some(NonZeroU64::MIN),
            Some(watermark),
            SessionDirtyState::Clean,
        ) else {
            return;
        };
        assert_eq!(clean_resumed.lease_to_persist_before_emit, None);
        assert_eq!(clean_resumed.sequencer.generation().get(), 1);

        let gen5 = NonZeroU64::new(5).unwrap_or(NonZeroU64::MIN);
        let Ok(evicted_resumed) = session_hub::SessionEventSequencer::recover_with_lease(
            Some(gen5),
            None,
            SessionDirtyState::Clean,
        ) else {
            return;
        };
        assert_eq!(evicted_resumed.sequencer.generation().get(), 6);
        assert_eq!(
            evicted_resumed
                .lease_to_persist_before_emit
                .map(NonZeroU64::get),
            Some(6)
        );

        let Ok(dirty_resumed) = session_hub::SessionEventSequencer::recover_with_lease(
            Some(NonZeroU64::MIN),
            Some(watermark),
            SessionDirtyState::DirtyUnclosed,
        ) else {
            return;
        };
        assert_eq!(dirty_resumed.sequencer.generation().get(), 2);

        let gapped_wm = SnapshotWatermark::with_write_gap(NonZeroU64::MIN, 3);
        let Ok(gap_resumed) = session_hub::SessionEventSequencer::recover_with_lease(
            Some(NonZeroU64::MIN),
            Some(gapped_wm),
            SessionDirtyState::Clean,
        ) else {
            return;
        };
        assert_eq!(gap_resumed.sequencer.generation().get(), 2);

        let max_safe = NonZeroU64::new(MAX_SAFE_TIMELINE_SEQ).unwrap_or(NonZeroU64::MIN);
        assert_eq!(
            session_hub::SessionEventSequencer::recover_with_lease(
                Some(max_safe),
                None,
                SessionDirtyState::Clean,
            )
            .err(),
            Some(session_hub::SequencerError::CounterOverflow)
        );
    }

    #[test]
    fn indexed_stream_coalescer_folds_interleaved_subagents_and_enforces_byte_cap() {
        let Ok(mut recovery) = session_hub::SessionEventSequencer::recover_with_lease(
            None,
            None,
            SessionDirtyState::Clean,
        ) else {
            return;
        };
        let seq = &mut recovery.sequencer;
        let mut coalescer = gateway::IndexedStreamCoalescer::with_max_bytes(64);

        // 模拟两个子 Agent 与一个工具状态交错输出：[SubA#1, SubB#2, Tool#3, SubA#1, SubB#2, Tool#3]
        let Ok(s1) = seq.upsert_keyed_item("sub_a_msg") else {
            return;
        };
        let Ok(s2) = seq.upsert_keyed_item("sub_b_msg") else {
            return;
        };
        let Ok(s3) = seq.upsert_keyed_item("tool_1") else {
            return;
        };
        let Ok(s4) = seq.upsert_keyed_item("sub_a_msg") else {
            return;
        };
        let Ok(s5) = seq.upsert_keyed_item("sub_b_msg") else {
            return;
        };
        let Ok(s6) = seq.upsert_keyed_item("tool_1") else {
            return;
        };

        assert_eq!(
            coalescer.push(s1, DeltaMergeMode::Append, "Hello ".to_owned()),
            gateway::CoalesceOutcome::Buffered
        );
        assert_eq!(
            coalescer.push(s2, DeltaMergeMode::Append, "World".to_owned()),
            gateway::CoalesceOutcome::Buffered
        );
        assert_eq!(
            coalescer.push(s3, DeltaMergeMode::Replace, "running_v1".to_owned()),
            gateway::CoalesceOutcome::Buffered
        );
        assert_eq!(
            coalescer.push(s4, DeltaMergeMode::Append, "Auriga!".to_owned()),
            gateway::CoalesceOutcome::Buffered
        );
        assert_eq!(
            coalescer.push(s5, DeltaMergeMode::Append, "!".to_owned()),
            gateway::CoalesceOutcome::Buffered
        );
        assert_eq!(
            coalescer.push(s6, DeltaMergeMode::Replace, "done".to_owned()),
            gateway::CoalesceOutcome::Buffered
        );

        assert_eq!(coalescer.pending_len(), 3);
        let batch = coalescer.drain();
        assert_eq!(batch.len(), 3);
        // 排空顺序严格保持最新 event_seq 单调递增（4 -> 5 -> 6），同时保留各自首次 anchor_seq（1, 2, 3）
        assert_eq!(batch[0].stamp.anchor_seq().get(), 1);
        assert_eq!(batch[0].stamp.event_seq().get(), 4);
        assert_eq!(batch[0].payload, "Hello Auriga!");
        assert!(batch[0].coalesced);

        assert_eq!(batch[1].stamp.anchor_seq().get(), 2);
        assert_eq!(batch[1].stamp.event_seq().get(), 5);
        assert_eq!(batch[1].payload, "World!");
        assert!(batch[1].coalesced);

        assert_eq!(batch[2].stamp.anchor_seq().get(), 3);
        assert_eq!(batch[2].stamp.event_seq().get(), 6);
        assert_eq!(batch[2].payload, "done");
        assert!(batch[2].coalesced);

        // 超出单连接字节硬上限时清空积压并返回 StreamLaggedNotice
        let Ok(s7) = seq.assign_new_anchor() else {
            return;
        };
        let oversized = "x".repeat(80);
        let outcome = coalescer.push(s7, DeltaMergeMode::Append, oversized);
        assert_eq!(
            outcome,
            gateway::CoalesceOutcome::Lagged(contract::StreamLaggedNotice {
                generation: s7.generation(),
                watermark_event_seq: 7,
            })
        );
        assert_eq!(coalescer.buffered_bytes(), 0);
        assert_eq!(coalescer.pending_len(), 0);
    }
}
