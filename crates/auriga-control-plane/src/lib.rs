//! Auriga 核心控制面与统一响应式共享通信引擎。
//!
//! 本 Crate 对齐核心控制面数据库（`control.db`）的单一 ACID 事务边界，内聚三大垂直业务域与单一共享通信入口：
//! - [`trust`]：节点身份密钥、客户端信任账本、单会话控制权（`ControlEpoch`）与编译期能力令牌签发；
//! - [`session_hub`]：会话接入统一事件定序器（[`session_hub::SessionEventSequencer`]）、50 主会话容量池、
//!   30 分钟无活动回收、共享输入队列、执行调度与严格权限审批；
//! - [`ops`]：最小操作审计、三态原生会话删除清理与分组件一致性备份恢复；
//! - [`gateway`]：单一共享通信入口（三条接入路径统一走本入口，按连接握手认证结果授予 `LocalOwner` 或 `RemoteClient` 权限范围）。

/// 身份信任、会话控制权锁与编译期防越权能力令牌模块。
///
/// # 编译期能力边界
///
/// 能力令牌与连接授权凭证只能由本 Crate 在核验后签发。外部 Crate 只能按引用接收验证凭证，
/// 不能凭空构造、复制，也不能从远程连接凭空获取本机 Owner 令牌：
///
/// ```
/// use auriga_control_plane::gateway::{ConnectionGrant, LocalOwnerConnector, RemoteClientConnector};
/// use auriga_control_plane::trust::{ClientReadToken, LocalOwnerToken, SessionWriteToken};
///
/// fn _accepts(
///     _: &ClientReadToken,
///     _: SessionWriteToken,
///     _: &LocalOwnerToken,
///     _: &ConnectionGrant,
///     _: &LocalOwnerConnector,
///     _: &RemoteClientConnector,
/// ) {}
/// ```
///
/// 外部不得凭空获取本机 Owner 令牌：
///
/// ```compile_fail,E0624
/// use auriga_control_plane::trust::LocalOwnerToken;
///
/// let _owner = LocalOwnerToken::acquire_for_local_process_owner();
/// ```
///
/// 外部不得绕过核验直接签发客户端读写令牌：
///
/// ```compile_fail,E0425
/// use auriga_control_plane::trust;
///
/// let _tokens = trust::issue_verified_tokens_for_gate(1, auriga_contract::ControlEpoch::new(1, 1));
/// ```
///
/// 外部不得通过结构体字面量伪造令牌：
///
/// ```compile_fail,E0451
/// use auriga_control_plane::trust::ClientReadToken;
///
/// let _read = ClientReadToken { auth_generation: 1 };
/// ```
///
/// 写控制令牌不可复制，防止被顶号后继续缓存复用：
///
/// ```compile_fail,E0382
/// use auriga_control_plane::trust::SessionWriteToken;
///
/// fn _duplicate(token: SessionWriteToken) -> (SessionWriteToken, SessionWriteToken) {
///     (token, token)
/// }
/// ```
///
/// 读令牌同样不可复制：
///
/// ```compile_fail,E0382
/// use auriga_control_plane::trust::ClientReadToken;
///
/// fn _duplicate(token: ClientReadToken) -> (ClientReadToken, ClientReadToken) {
///     (token, token)
/// }
/// ```
///
/// 本机 Owner 令牌不可复制：
///
/// ```compile_fail,E0382
/// use auriga_control_plane::trust::LocalOwnerToken;
///
/// fn _duplicate(token: LocalOwnerToken) -> (LocalOwnerToken, LocalOwnerToken) {
///     (token, token)
/// }
/// ```
///
/// 外部即使持有 `LocalOwnerToken` 也无法自行伪造本机连接受理器：
///
/// ```compile_fail,E0624
/// use auriga_control_plane::gateway::LocalOwnerConnector;
/// use auriga_control_plane::trust::LocalOwnerToken;
///
/// fn _forge(token: LocalOwnerToken) -> LocalOwnerConnector {
///     LocalOwnerConnector::new(token)
/// }
/// ```
///
/// 外部不得从连接授权句柄中按值移出内部 `LocalOwnerToken` 另作他用：
///
/// ```compile_fail,E0507
/// use auriga_control_plane::gateway::ConnectionGrant;
/// use auriga_control_plane::trust::LocalOwnerToken;
///
/// fn _steal(grant: &ConnectionGrant) -> Option<LocalOwnerToken> {
///     grant.owner_token().map(|tok| *tok)
/// }
/// ```
pub mod trust {
    use auriga_contract::ControlEpoch;

    /// 已通过身份与未撤销状态核验的客户端只读访问凭证。
    ///
    /// 仅可由本 Crate 签发；不实现 `Clone` / `Copy`，防止被外部长期缓存或复制扩散。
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

        // 核验签发流程随 Milestone 2 的 trust 业务落地，当前骨架仅由单元测试调用。
        #[cfg_attr(
            not(test),
            expect(dead_code, reason = "签发流程随 Milestone 2 落地，当前仅测试调用")
        )]
        pub(crate) const fn issue(auth_generation: u64) -> Self {
            Self { auth_generation }
        }
    }

    /// 已核验持有目标主会话独占写控制权的凭证（绑定签发时的 `ControlEpoch`）。
    ///
    /// 仅可由本 Crate 签发；不实现 `Clone` / `Copy`。`ControlEpoch` 是运行期可变状态，
    /// 类型只能证明“签发时核验通过”，实际写入时仍须由控制面在串行化点重新校验代际。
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
            expect(dead_code, reason = "签发流程随 Milestone 2 落地，当前仅测试调用")
        )]
        pub(crate) const fn issue(control_epoch: ControlEpoch) -> Self {
            Self { control_epoch }
        }
    }

    /// 仅限本机进程所有者（Tauri 进程内桌面通道或经当前用户 SID 核验的本机 Owner Named Pipe）持有的宿主管控凭证。
    #[derive(Debug, Eq, PartialEq)]
    pub struct LocalOwnerToken {
        _private: (),
    }

    impl LocalOwnerToken {
        /// 由控制面在核验操作系统当前用户所有权后受控签发（核验流程随 Milestone 2 落地）。
        #[cfg_attr(
            not(test),
            expect(dead_code, reason = "签发流程随 Milestone 2 落地，当前仅测试调用")
        )]
        #[must_use]
        pub(crate) const fn acquire_for_local_process_owner() -> Self {
            Self { _private: () }
        }
    }

    /// 控制面内部单元测试专用的令牌签发入口（不进入非测试构建）。
    #[cfg(test)]
    #[must_use]
    pub(crate) const fn issue_verified_tokens_for_gate(
        auth_generation: u64,
        control_epoch: ControlEpoch,
    ) -> (ClientReadToken, SessionWriteToken) {
        (
            ClientReadToken::issue(auth_generation),
            SessionWriteToken::issue(control_epoch),
        )
    }
}

/// 会话接入统一事件定序器、容量回收、共享队列与严格权限审批中枢边界。
pub mod session_hub {
    use std::fmt;
    use std::num::NonZeroU64;

    use auriga_contract::TimelineEventStamp;
    use auriga_transcript::SnapshotWatermark;

    /// 默认活跃加载主会话名额上限（子 Agent 会话继承所属主树，不单独占用名额）。
    pub const DEFAULT_MAX_ACTIVE_SESSIONS: usize = 50;

    /// 可安全释放主会话的默认无活动自动回收阈值（30 分钟）。
    pub const DEFAULT_IDLE_RECLAIM_SECONDS: u64 = 30 * 60;

    /// 单个主会话共享输入队列的最大等待槽位数。
    pub const MAX_QUEUED_INPUTS_PER_SESSION: usize = 3;

    /// 会话接入统一事件定序器可能返回的错误。
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub enum SequencerError {
        /// 原位更新引用的首次锚点序号尚未在当前代际出现（`anchor_seq > last_event_seq`）。
        UnknownFutureAnchor {
            /// 请求原位更新的锚点序号。
            anchor_seq: NonZeroU64,
            /// 当前代际已分配的最大事件序号。
            last_event_seq: u64,
        },
        /// 64 位事件序号或代际计数溢出。
        CounterOverflow,
    }

    impl fmt::Display for SequencerError {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            match self {
                Self::UnknownFutureAnchor {
                    anchor_seq,
                    last_event_seq,
                } => write!(
                    f,
                    "原位更新锚点 ({anchor_seq}) 超出当前已分配最大事件序号 ({last_event_seq})"
                ),
                Self::CounterOverflow => f.write_str("会话时间线代际或事件序号溢出 u64 上限"),
            }
        }
    }

    impl std::error::Error for SequencerError {}

    /// 主会话接入层的唯一事件定序器（Single Sequencer）。
    ///
    /// 在主会话接收下行 ACP 实时通知或标准重放事件的第一入口统一分配 [`TimelineEventStamp`]，
    /// 供实时 `CursorStream`（含弱网帧合并）与 `transcript.db` 快照持久化共同消费，消除双轨各自编号导致的错位。
    #[derive(Clone, Debug, Eq, PartialEq)]
    pub struct SessionEventSequencer {
        generation: NonZeroU64,
        last_event_seq: u64,
    }

    impl SessionEventSequencer {
        /// 为全新创建的会话构造初始定序器（`generation = 1, last_event_seq = 0`）。
        #[must_use]
        pub const fn new_fresh() -> Self {
            Self {
                generation: NonZeroU64::MIN,
                last_event_seq: 0,
            }
        }

        /// 从 `transcript.db` 已持久化的快照水位恢复定序器：
        /// - 若快照连续无缺口，沿用原 `generation` 并从 `last_event_seq + 1` 续接编号；
        /// - 若快照曾发生写入缺口（`has_write_gap == true`），自动推进至 `generation + 1` 并从 `1` 重新编号，
        ///   防止客户端误将含缺口的快照当作无损连续流续订。
        ///
        /// # Errors
        ///
        /// 当存在写入缺口需要递增代际且 `generation == u64::MAX` 时返回 [`SequencerError::CounterOverflow`]。
        pub fn resume_from_watermark(watermark: SnapshotWatermark) -> Result<Self, SequencerError> {
            if watermark.has_write_gap() {
                let next_gen = watermark
                    .generation()
                    .checked_add(1)
                    .ok_or(SequencerError::CounterOverflow)?;
                Ok(Self {
                    generation: next_gen,
                    last_event_seq: 0,
                })
            } else {
                Ok(Self {
                    generation: watermark.generation(),
                    last_event_seq: watermark.last_event_seq(),
                })
            }
        }

        /// 当标准重放发现外部 CLI 改写原生历史并重建快照时，显式推进时间线代际并重置代际内事件计数。
        ///
        /// # Errors
        ///
        /// 当 `generation == u64::MAX` 时返回 [`SequencerError::CounterOverflow`]。
        pub fn advance_generation(&mut self) -> Result<NonZeroU64, SequencerError> {
            let next_gen = self
                .generation
                .checked_add(1)
                .ok_or(SequencerError::CounterOverflow)?;
            self.generation = next_gen;
            self.last_event_seq = 0;
            Ok(next_gen)
        }

        /// 为首次出现的新时间线条目分配统一事件编号（`anchor_seq == event_seq`）。
        ///
        /// # Errors
        ///
        /// 当 `last_event_seq == u64::MAX` 时返回 [`SequencerError::CounterOverflow`]。
        pub fn assign_new_anchor(&mut self) -> Result<TimelineEventStamp, SequencerError> {
            let next_raw = self
                .last_event_seq
                .checked_add(1)
                .ok_or(SequencerError::CounterOverflow)?;
            let next_seq = NonZeroU64::new(next_raw).ok_or(SequencerError::CounterOverflow)?;
            self.last_event_seq = next_raw;
            Ok(TimelineEventStamp::new_anchor(self.generation, next_seq))
        }

        /// 为已存在的工具调用或条目分配原位状态更新编号（分配新 `event_seq`，保留原 `anchor_seq` 不变）。
        ///
        /// # Errors
        ///
        /// - 当 `anchor_seq > last_event_seq` 时返回 [`SequencerError::UnknownFutureAnchor`]（且不推进序号）；
        /// - 当 `last_event_seq == u64::MAX` 时返回 [`SequencerError::CounterOverflow`]。
        pub fn assign_in_place_update(
            &mut self,
            anchor_seq: NonZeroU64,
        ) -> Result<TimelineEventStamp, SequencerError> {
            if anchor_seq.get() > self.last_event_seq {
                return Err(SequencerError::UnknownFutureAnchor {
                    anchor_seq,
                    last_event_seq: self.last_event_seq,
                });
            }
            let next_raw = self
                .last_event_seq
                .checked_add(1)
                .ok_or(SequencerError::CounterOverflow)?;
            let next_seq = NonZeroU64::new(next_raw).ok_or(SequencerError::CounterOverflow)?;
            let stamp =
                TimelineEventStamp::try_in_place_update(self.generation, next_seq, anchor_seq)
                    .map_err(|_| SequencerError::UnknownFutureAnchor {
                        anchor_seq,
                        last_event_seq: self.last_event_seq,
                    })?;
            self.last_event_seq = next_raw;
            Ok(stamp)
        }

        /// 返回当前定序器的连续水位快照。
        #[must_use]
        pub const fn current_watermark(&self) -> SnapshotWatermark {
            SnapshotWatermark::continuous(self.generation, self.last_event_seq)
        }
    }
}

/// 最小审计、会话数据生命周期清理与一致性备份恢复边界。
pub mod ops {
    /// 备份包是否显式排除可重建的展示快照库（`transcript.db`）。
    pub const BACKUP_EXCLUDES_TRANSCRIPT_CACHE: bool = true;
}

/// 传输无关的单一响应式共享通信入口。
///
/// 桌面进程内 IPC、本机 Owner Named Pipe（CLI 及附着模式的桌面端）与远程同源 Web WSS
/// 三条接入路径**全部统一走本通信入口**处理 `Command`、`Watch` 与 `CursorStream`，
/// 不再拆分为“协同走网关、管控走旁路直连”的两套通道；本机与远程的区别仅体现在连接握手时授予的 [`ConnectionGrant`]。
pub mod gateway {
    use auriga_contract::{AccessScope, CoalescePolicy};

    use crate::trust::{ClientReadToken, LocalOwnerToken};

    /// 单个已建立连接在共享通信入口内持有的不可伪造权限凭证。
    ///
    /// 不实现 `Clone` / `Copy`；通信引擎在分发每条 `Command` 或订阅请求时从该凭证核验读取资格与本机 Owner 资格。
    #[derive(Debug)]
    pub struct ConnectionGrant {
        read_token: ClientReadToken,
        owner_token: Option<LocalOwnerToken>,
        coalesce_policy: CoalescePolicy,
    }

    impl ConnectionGrant {
        /// 返回该连接在握手时被授予的权限范围。
        #[must_use]
        pub const fn access_scope(&self) -> AccessScope {
            if self.owner_token.is_some() {
                AccessScope::LocalOwner
            } else {
                AccessScope::RemoteClient
            }
        }

        /// 返回该连接绑定的流增量合并策略。
        #[must_use]
        pub const fn coalesce_policy(&self) -> CoalescePolicy {
            self.coalesce_policy
        }

        /// 借用连接持有的已核验只读凭证。
        #[must_use]
        pub const fn read_token(&self) -> &ClientReadToken {
            &self.read_token
        }

        /// 借用本机 Owner 凭证（远程连接恒返回 `None`，从机制上阻断远程连接调用本机宿主管控指令）。
        #[must_use]
        pub const fn owner_token(&self) -> Option<&LocalOwnerToken> {
            self.owner_token.as_ref()
        }
    }

    /// 本机进程所有者连接受理器（服务进程内桌面 IPC 与经当前用户 SID 核验的本机 Owner Named Pipe）。
    ///
    /// 仅可由控制面在核验本机进程所有权后构造，不可复制。
    #[derive(Debug)]
    pub struct LocalOwnerConnector {
        _owner_proof: LocalOwnerToken,
        coalesce_policy: CoalescePolicy,
    }

    impl LocalOwnerConnector {
        #[cfg_attr(
            not(test),
            expect(dead_code, reason = "对外签发入口随 Milestone 2 目录锁与管道握手落地")
        )]
        #[must_use]
        pub(crate) const fn new(owner_proof: LocalOwnerToken) -> Self {
            Self {
                _owner_proof: owner_proof,
                coalesce_policy: CoalescePolicy::MicroBatch16Ms,
            }
        }

        /// 受理本机连接（进程内桌面通道或经 SID 核验的 Owner Named Pipe）并授予 `LocalOwner` 权限范围。
        #[cfg_attr(
            not(test),
            expect(dead_code, reason = "连接受理流程随 Milestone 2 共享通信引擎落地")
        )]
        #[must_use]
        pub(crate) const fn accept_local_connection(
            &self,
            auth_generation: u64,
        ) -> ConnectionGrant {
            ConnectionGrant {
                read_token: ClientReadToken::issue(auth_generation),
                owner_token: Some(LocalOwnerToken::acquire_for_local_process_owner()),
                coalesce_policy: self.coalesce_policy,
            }
        }
    }

    /// 远程受信客户端连接受理器（服务热插拔同源 Web WSS 通道）。
    ///
    /// 内部零 `LocalOwnerToken` 状态；由其受理的任何连接在结构上恒为 `AccessScope::RemoteClient`
    /// 且 `owner_token()` 恒为 `None`。
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub struct RemoteClientConnector {
        coalesce_policy: CoalescePolicy,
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
                coalesce_policy: CoalescePolicy::AdaptiveBackpressure,
            }
        }

        /// 返回远程连接器绑定的增量帧合并策略。
        #[must_use]
        pub const fn coalesce_policy(self) -> CoalescePolicy {
            self.coalesce_policy
        }

        /// 在完成远程客户端 JWS 身份与未撤销核验后，授予 `RemoteClient` 范围的连接凭证。
        #[cfg_attr(
            not(test),
            expect(dead_code, reason = "远程认证握手随 Milestone 2 共享通信引擎落地")
        )]
        #[must_use]
        pub(crate) const fn accept_verified_remote_client(
            self,
            read_token: ClientReadToken,
        ) -> ConnectionGrant {
            ConnectionGrant {
                read_token,
                owner_token: None,
                coalesce_policy: self.coalesce_policy,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU64;

    use super::*;
    use auriga_contract::{AccessScope, CoalescePolicy, ControlEpoch};
    use auriga_transcript::SnapshotWatermark;

    #[test]
    fn unified_gateway_grants_distinct_scopes_on_same_ingress() {
        let epoch = ControlEpoch::new(0xA1, 7);
        let (read_tok, write_tok) = trust::issue_verified_tokens_for_gate(3, epoch);
        assert_eq!(read_tok.auth_generation(), 3);
        assert_eq!(write_tok.control_epoch(), epoch);

        let local_connector = gateway::LocalOwnerConnector::new(
            trust::LocalOwnerToken::acquire_for_local_process_owner(),
        );
        let local_grant = local_connector.accept_local_connection(1);
        assert_eq!(local_grant.access_scope(), AccessScope::LocalOwner);
        assert!(local_grant.owner_token().is_some());
        assert_eq!(
            local_grant.coalesce_policy(),
            CoalescePolicy::MicroBatch16Ms
        );

        let remote_connector = gateway::RemoteClientConnector::new();
        let remote_grant = remote_connector.accept_verified_remote_client(read_tok);
        assert_eq!(remote_grant.access_scope(), AccessScope::RemoteClient);
        assert!(remote_grant.owner_token().is_none());
        assert_eq!(remote_grant.read_token().auth_generation(), 3);
        assert_eq!(
            remote_grant.coalesce_policy(),
            CoalescePolicy::AdaptiveBackpressure
        );

        assert_eq!(session_hub::DEFAULT_MAX_ACTIVE_SESSIONS, 50);
        const { assert!(ops::BACKUP_EXCLUDES_TRANSCRIPT_CACHE) };
    }

    #[test]
    fn session_event_sequencer_unifies_live_stream_in_place_updates_and_snapshot_recovery() {
        let mut seq = session_hub::SessionEventSequencer::new_fresh();

        // 1. 首次出现工具调用条目（event_seq = 1, anchor_seq = 1）与后续文本（event_seq = 2, anchor_seq = 2）
        let tool_start = seq.assign_new_anchor();
        let follow_text = seq.assign_new_anchor();
        assert!(tool_start.is_ok() && follow_text.is_ok());
        let Ok(tool_stamp) = tool_start else { return };
        let Ok(text_stamp) = follow_text else { return };
        assert_eq!(tool_stamp.event_seq().get(), 1);
        assert_eq!(tool_stamp.anchor_seq().get(), 1);
        assert_eq!(text_stamp.event_seq().get(), 2);
        assert_eq!(text_stamp.anchor_seq().get(), 2);

        // 2. 工具晚完成原位更新：分配 event_seq = 3，但保留首次 anchor_seq = 1 不重排后续文字
        let tool_done = seq.assign_in_place_update(tool_stamp.anchor_seq());
        assert!(tool_done.is_ok());
        if let Ok(done_stamp) = tool_done {
            assert_eq!(done_stamp.generation().get(), 1);
            assert_eq!(done_stamp.event_seq().get(), 3);
            assert_eq!(done_stamp.anchor_seq().get(), 1);
            assert!(done_stamp.is_in_place_update());
        }

        // 3. 非法未来锚点必须被拒绝且不污染当前序号（仍停留在 3）
        let future_anchor = NonZeroU64::new(99).unwrap_or(NonZeroU64::MIN);
        assert!(matches!(
            seq.assign_in_place_update(future_anchor),
            Err(session_hub::SequencerError::UnknownFutureAnchor {
                last_event_seq: 3,
                ..
            })
        ));

        // 4. 重启后从无缺口快照恢复：保持 generation = 1，下一条从 4 继续编号
        let watermark = seq.current_watermark();
        let resumed = session_hub::SessionEventSequencer::resume_from_watermark(watermark);
        assert!(resumed.is_ok());
        if let Ok(mut resumed_seq) = resumed {
            let next = resumed_seq.assign_new_anchor();
            assert!(next.is_ok());
            if let Ok(next_stamp) = next {
                assert_eq!(next_stamp.generation().get(), 1);
                assert_eq!(next_stamp.event_seq().get(), 4);
            }
        }

        // 5. 若快照曾发生磁盘写入缺口，恢复时自动推进至 generation = 2 并从 1 重新编号
        let gapped = SnapshotWatermark::with_write_gap(NonZeroU64::MIN, 3);
        let recovered = session_hub::SessionEventSequencer::resume_from_watermark(gapped);
        assert!(recovered.is_ok());
        if let Ok(mut recovered_seq) = recovered {
            let first_after_gap = recovered_seq.assign_new_anchor();
            assert!(first_after_gap.is_ok());
            if let Ok(stamp) = first_after_gap {
                assert_eq!(stamp.generation().get(), 2);
                assert_eq!(stamp.event_seq().get(), 1);
            }
        }
    }
}
